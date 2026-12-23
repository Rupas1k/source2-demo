use crate::input::ReplayBytes;
use serde::Serialize;
use source2_demo::prelude::*;
use source2_demo::reader::{Command, SeekableReader};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::rc::Rc;

#[derive(Serialize)]
pub struct MessageLocation {
    command: usize,
    child: usize,
    tick: i32,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FieldSource {
    Creation { location: MessageLocation },
    Update { location: MessageLocation },
    Baseline { class_id: i32, tick: i32 },
}

enum Origin {
    Creation(usize, usize),
    Update(usize, usize),
    Baseline(i32, usize),
}

#[derive(Default)]
struct FieldTrace {
    handle: u32,
    command: usize,
    child: usize,
    stop_command: usize,
    collecting: bool,
    finished: bool,
    writes: Vec<(Vec<u16>, FieldValue)>,
    sources: HashMap<Vec<u16>, (Origin, FieldValue)>,
}

#[observer]
#[uses_string_tables]
impl FieldTrace {
    #[on_message]
    fn track_packet_message(&mut self, id: u32) -> ObserverResult {
        self.collecting = id == SvcMessages::SvcPacketEntities as u32;
        self.child += 1;
        Ok(())
    }

    #[on_message]
    fn track_demo_command(&mut self, _: EDemoCommands) -> ObserverResult {
        if self.command == self.stop_command {
            self.finished = true;
            anyhow::bail!("Field trace complete");
        }
        self.command += 1;
        self.child = 0;
        self.collecting = false;
        Ok(())
    }

    #[should_capture_entity_fields]
    fn captures_target(&self, entity: &Entity) -> bool {
        self.collecting && entity.handle() == self.handle
    }

    #[on_field_update]
    fn track_field_updates(
        &mut self,
        entity: &Entity,
        updates: &[EntityFieldUpdate],
    ) -> ObserverResult {
        if entity.handle() == self.handle {
            self.writes.extend(
                updates
                    .iter()
                    .map(|update| (update.path.clone(), update.after.clone())),
            );
        }
        Ok(())
    }

    #[on_entity]
    fn track_entity(&mut self, event: EntityEvents, entity: &Entity) -> ObserverResult {
        if entity.handle() != self.handle {
            return Ok(());
        }
        match event {
            EntityEvents::Created => {
                self.sources.clear();
                for field in entity.fields() {
                    if let Some(value) = field.value {
                        self.sources.insert(
                            field.path,
                            (
                                Origin::Baseline(entity.class().id(), self.command),
                                value.clone(),
                            ),
                        );
                    }
                }
            }
            EntityEvents::Deleted => {
                self.sources.clear();
                self.writes.clear();
                return Ok(());
            }
            EntityEvents::Updated => {}
        }
        for (path, value) in self.writes.drain(..) {
            let origin = match event {
                EntityEvents::Created => Origin::Creation(self.command, self.child - 1),
                _ => Origin::Update(self.command, self.child - 1),
            };
            self.sources.insert(path, (origin, value));
        }
        Ok(())
    }
}

pub(crate) struct FieldCursor {
    parser: Parser<'static, SeekableReader<Cursor<ReplayBytes>>>,
    trace: Rc<RefCell<FieldTrace>>,
    handle: u32,
    stop_command: usize,
}

impl FieldCursor {
    fn start(file: &ReplayBytes, handle: u32, stop_command: usize) -> Result<Self, String> {
        let mut parser =
            Parser::from_reader(Cursor::new(file.clone())).map_err(|error| error.to_string())?;
        let trace = parser.add_observer(FieldTrace {
            handle,
            stop_command,
            ..Default::default()
        });
        Ok(Self {
            parser,
            trace,
            handle,
            stop_command,
        })
    }

    fn reusable(&self, handle: u32, stop_command: usize) -> bool {
        self.handle == handle && self.stop_command <= stop_command
    }

    fn advance_to(&mut self, stop_command: usize) -> Result<(), String> {
        let finished = self.trace.borrow().finished;
        if finished && self.stop_command == stop_command {
            return Ok(());
        }
        if finished {
            let mut trace = self.trace.borrow_mut();
            // The previous run stopped without advancing past its command.
            trace.command = self.stop_command + 1;
            trace.child = 0;
            trace.collecting = false;
            trace.finished = false;
            trace.writes.clear();
            trace.stop_command = stop_command;
        }
        self.stop_command = stop_command;
        let result = self.parser.run_to_end();
        if !self.trace.borrow().finished {
            result.map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn source(
        &self,
        commands: &[Command],
        path: &[u16],
        expected: &FieldValue,
    ) -> Option<FieldSource> {
        let tick = |command: usize| commands[command].tick.max(0);
        let location = |command, child| MessageLocation {
            command,
            child,
            tick: tick(command),
        };
        self.trace
            .borrow()
            .sources
            .get(path)
            .filter(|(_, value)| value == expected)
            .map(|(origin, _)| match *origin {
                Origin::Creation(command, child) => FieldSource::Creation {
                    location: location(command, child),
                },
                Origin::Update(command, child) => FieldSource::Update {
                    location: location(command, child),
                },
                Origin::Baseline(class_id, command) => FieldSource::Baseline {
                    class_id,
                    tick: tick(command),
                },
            })
    }
}

pub(crate) fn find(
    cursor: &mut Option<FieldCursor>,
    file: &ReplayBytes,
    commands: &[Command],
    position: usize,
    handle: u32,
    path: &[u16],
    expected: &FieldValue,
) -> Result<Option<FieldSource>, String> {
    let Some(stop_command) = commands
        .partition_point(|command| command.range.end <= position)
        .checked_sub(1)
    else {
        return Ok(None);
    };
    let reuse = cursor
        .as_ref()
        .is_some_and(|current| current.reusable(handle, stop_command));
    if !reuse {
        *cursor = Some(FieldCursor::start(file, handle, stop_command)?);
    }
    let cursor = cursor.as_mut().expect("field cursor");
    cursor.advance_to(stop_command)?;
    Ok(cursor.source(commands, path, expected))
}
