use crate::input::{ReplayFile, ReplayReader};
use crate::session::format_field_value;
use serde::Serialize;
use source2_demo::prelude::*;
use source2_demo::reader::{Command, SeekableReader};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Serialize)]
pub struct EntityChange {
    index: u32,
    handle: u32,
    class: String,
    operation: &'static str,
    class_id: i32,
    fields: Vec<FieldChange>,
}

#[derive(Serialize)]
struct FieldChange {
    path: Vec<u16>,
    name: String,
    kind: String,
    #[serde(rename = "decodedAs")]
    decoded_as: &'static str,
    before: Option<String>,
    after: Option<String>,
}

pub struct TableChange {
    pub id: i32,
    pub name: String,
    pub created: bool,
    pub rows: Vec<StringTableRow>,
}

#[derive(Default)]
struct PacketTarget {
    target: (usize, usize),
    command: usize,
    child: usize,
    matched: bool,
    collecting: bool,
    finished: bool,
}

impl PacketTarget {
    fn new(command: usize, child: usize) -> Self {
        Self {
            target: (command, child),
            ..Default::default()
        }
    }

    fn is_target_command(&self) -> bool {
        self.command == self.target.0
    }

    fn track_message(&mut self, relevant: bool) {
        self.collecting = (self.command, self.child) == self.target && relevant;
        self.matched |= self.collecting;
        self.child += 1;
    }

    fn finish_command(&mut self) -> ObserverResult {
        if self.is_target_command() {
            self.finished = true;
            anyhow::bail!("Packet inspection complete");
        }
        self.command += 1;
        self.child = 0;
        self.collecting = false;
        Ok(())
    }
}

#[derive(Default)]
struct EntityChanges {
    needs_history: bool,
    packet: PacketTarget,
    changes: Vec<EntityChange>,
    fields: Vec<FieldChange>,
}

#[observer]
#[uses_string_tables]
impl EntityChanges {
    #[wants_full_packet_snapshot]
    fn is_target_snapshot(&self) -> bool {
        self.packet.is_target_command()
    }

    #[on_message]
    fn track_packet_message(&mut self, id: u32) -> ObserverResult {
        self.packet
            .track_message(id == SvcMessages::SvcPacketEntities as u32);
        Ok(())
    }

    #[on_message]
    fn track_demo_command(&mut self, _: EDemoCommands) -> ObserverResult {
        self.packet.finish_command()
    }

    #[wants_entity_field_updates]
    fn is_collecting_fields(&self) -> bool {
        self.packet.collecting
    }

    #[on_field_update]
    fn track_field_updates(&mut self, updates: &[EntityFieldUpdate]) -> ObserverResult {
        self.fields.extend(updates.iter().map(|update| FieldChange {
            path: update.path.clone(),
            name: update.name.clone(),
            kind: update.field_type.clone(),
            decoded_as: update.after.type_name(),
            before: update.before.as_ref().map(format_field_value),
            after: Some(format_field_value(&update.after)),
        }));
        Ok(())
    }

    #[on_entity]
    fn track_entity(&mut self, event: EntityEvents, entity: &Entity) -> ObserverResult {
        if self.packet.collecting {
            self.needs_history |= match event {
                EntityEvents::Created => false,
                EntityEvents::Updated => self.fields.iter().any(|field| field.before.is_none()),
                EntityEvents::Deleted => true,
            };
            if matches!(event, EntityEvents::Deleted) {
                self.fields
                    .extend(entity.fields().into_iter().filter_map(|field| {
                        Some(FieldChange {
                            path: field.path,
                            name: field.name,
                            kind: field.field_type,
                            decoded_as: field.decoded_type.unwrap_or("None"),
                            before: Some(format_field_value(field.value?)),
                            after: None,
                        })
                    }));
            }
            self.changes.push(EntityChange {
                index: entity.index(),
                handle: entity.handle(),
                class: entity.class().name().to_owned(),
                class_id: entity.class().id(),
                fields: std::mem::take(&mut self.fields),
                operation: match event {
                    EntityEvents::Created => "Created",
                    EntityEvents::Updated => "Updated",
                    EntityEvents::Deleted => "Deleted",
                },
            });
        }
        Ok(())
    }
}

#[derive(Default)]
struct StringTableChanges {
    packet: PacketTarget,
    creating: bool,
    table: Option<TableChange>,
}

#[observer]
impl StringTableChanges {
    #[wants_full_packet_snapshot]
    fn is_target_snapshot(&self) -> bool {
        self.packet.is_target_command()
    }

    #[on_message]
    fn track_packet_message(&mut self, id: u32) -> ObserverResult {
        self.creating = id == SvcMessages::SvcCreateStringTable as u32;
        self.packet.track_message(matches!(
            SvcMessages::try_from(id as i32),
            Ok(SvcMessages::SvcCreateStringTable | SvcMessages::SvcUpdateStringTable)
        ));
        Ok(())
    }

    #[on_message]
    fn track_demo_command(&mut self, _: EDemoCommands) -> ObserverResult {
        self.packet.finish_command()
    }

    #[on_string_table]
    fn track_string_table(&mut self, table: &StringTable, modified: &[i32]) -> ObserverResult {
        if self.packet.collecting {
            self.table = Some(TableChange {
                id: table.index(),
                name: table.name().to_owned(),
                created: self.creating,
                rows: modified
                    .iter()
                    .map(|&index| table.get_row(index as usize).cloned())
                    .collect::<Result<_, _>>()?,
            });
        }
        Ok(())
    }
}

type ReplayParser = Parser<'static, SeekableReader<ReplayReader>>;

pub(super) struct EntityCursor {
    parser: ReplayParser,
    observer: Rc<RefCell<EntityChanges>>,
    from_snapshot: bool,
}

impl EntityCursor {
    fn new(file: &ReplayFile) -> Result<Self, String> {
        let mut parser = Parser::from_reader(file.reader()).map_err(|e| e.to_string())?;
        let observer = parser.register_observer::<EntityChanges>();
        Ok(Self {
            parser,
            observer,
            from_snapshot: false,
        })
    }

    fn read(
        &mut self,
        commands: &[Command],
        command: usize,
        child: usize,
        seek: bool,
    ) -> Result<EntityChanges, String> {
        self.observer.borrow_mut().packet = PacketTarget::new(command, child);
        let mut next = commands.partition_point(|c| c.range.end <= self.parser.replay_position());
        if seek
            && commands[next..command]
                .iter()
                .any(|c| c.id == EDemoCommands::DemFullPacket as u32)
        {
            let tick = commands[command - 1].tick;
            if tick > 0 {
                self.parser
                    .jump_to_tick(tick as u32)
                    .map_err(|e| e.to_string())?;
                next = commands.partition_point(|c| c.range.end <= self.parser.replay_position());
                self.from_snapshot = true;
            }
        }
        self.observer.borrow_mut().packet.command = next;
        inspect(
            &mut self.parser,
            &self.observer,
            |state| &state.packet,
            "Entity changes are unavailable for this packet snapshot.",
        )
    }
}

pub(super) fn changes(
    cached: &mut Option<Box<EntityCursor>>,
    commands: &[Command],
    file: &ReplayFile,
    command: usize,
    child: usize,
) -> Result<Vec<EntityChange>, String> {
    let target = commands.get(command).ok_or("Unknown demo command")?;
    let mut cursor = match cached.take() {
        Some(cursor) if cursor.parser.replay_position() < target.range.end => cursor,
        _ => Box::new(EntityCursor::new(file)?),
    };
    let mut state = cursor.read(commands, command, child, true)?;
    // Full packets can omit previous values, including fields needed for deletions.
    if cursor.from_snapshot && state.needs_history {
        drop(state);
        drop(cursor);
        cursor = Box::new(EntityCursor::new(file)?);
        state = cursor.read(commands, command, child, false)?;
    }
    if target.tick > 0 && target.id == EDemoCommands::DemPacket as u32 {
        *cached = Some(cursor);
    }
    Ok(state.changes)
}

pub fn table_changes(
    file: &ReplayFile,
    command: usize,
    child: usize,
) -> Result<TableChange, String> {
    let mut parser = Parser::from_reader(file.reader()).map_err(|e| e.to_string())?;
    let observer = parser.add_observer(StringTableChanges {
        packet: PacketTarget::new(command, child),
        ..Default::default()
    });
    let state = inspect(
        &mut parser,
        &observer,
        |observer| &observer.packet,
        "String-table changes are unavailable for this packet snapshot.",
    )?;
    state
        .table
        .ok_or_else(|| "String-table entries are unavailable for this packet.".to_owned())
}

fn inspect<T: Default>(
    parser: &mut ReplayParser,
    observer: &RefCell<T>,
    packet: impl FnOnce(&T) -> &PacketTarget,
    unavailable: &str,
) -> Result<T, String> {
    let result = parser.run_to_end();
    let mut state = observer.borrow_mut();
    let packet = packet(&state);
    if !packet.finished {
        result.map_err(|error| error.to_string())?;
    }
    if !packet.matched {
        return Err(unavailable.into());
    }
    Ok(std::mem::take(&mut *state))
}
