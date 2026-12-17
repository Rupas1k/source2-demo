use crate::input::ReplayBytes;
use serde::Serialize;
use source2_demo::prelude::*;
use source2_demo::reader::{Command, SeekableReader};
use std::cell::RefCell;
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
    path: Vec<u16>,
    command: usize,
    child: usize,
    stop_command: usize,
    collecting: bool,
    finished: bool,
    write: Option<FieldValue>,
    source: Option<(Origin, FieldValue)>,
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

    #[wants_entity_field_updates]
    fn is_collecting_fields(&self) -> bool {
        self.collecting
    }

    #[should_capture_entity_fields]
    fn captures_target(&self, entity: &Entity) -> bool {
        entity.handle() == self.handle
    }

    #[on_field_update]
    fn track_field_updates(
        &mut self,
        entity: &Entity,
        updates: &[EntityFieldUpdate],
    ) -> ObserverResult {
        if entity.handle() == self.handle {
            if let Some(write) = updates.iter().rev().find(|write| write.path == self.path) {
                self.write = Some(write.after.clone());
            }
        }
        Ok(())
    }

    #[on_entity]
    fn track_entity(&mut self, event: EntityEvents, entity: &Entity) -> ObserverResult {
        if entity.handle() != self.handle {
            return Ok(());
        }
        let write = self.write.take();
        match event {
            EntityEvents::Created => {
                self.source = if let Some(value) = write {
                    Some((Origin::Creation(self.command, self.child - 1), value))
                } else {
                    entity.field_value(&self.path).map(|value| {
                        (
                            Origin::Baseline(entity.class().id(), self.command),
                            value.clone(),
                        )
                    })
                };
            }
            EntityEvents::Updated => {
                if let Some(value) = write {
                    self.source = Some((Origin::Update(self.command, self.child - 1), value));
                }
            }
            EntityEvents::Deleted => self.source = None,
        }
        Ok(())
    }
}

pub(crate) struct FieldCursor {
    parser: Parser<'static, SeekableReader<Cursor<ReplayBytes>>>,
    trace: Rc<RefCell<FieldTrace>>,
    handle: u32,
    path: Vec<u16>,
    stop_command: usize,
}

impl FieldCursor {
    fn start(
        file: ReplayBytes,
        handle: u32,
        path: Vec<u16>,
        stop_command: usize,
    ) -> Result<Self, String> {
        let mut parser =
            Parser::from_reader(Cursor::new(file)).map_err(|error| error.to_string())?;
        let trace = parser.add_observer(FieldTrace {
            handle,
            path: path.clone(),
            stop_command,
            ..Default::default()
        });
        Ok(Self {
            parser,
            trace,
            handle,
            path,
            stop_command,
        })
    }

    /// Keep parsing the same field when the session has moved forward.
    /// A different field, or an earlier tick, has to start over: this trace only
    /// remembers the latest write.
    fn reusable(&self, handle: u32, path: &[u16], stop_command: usize) -> bool {
        self.handle == handle && self.path == path && self.stop_command <= stop_command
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
            trace.write = None;
            trace.stop_command = stop_command;
        }
        self.stop_command = stop_command;
        let result = self.parser.run_to_end();
        if !self.trace.borrow().finished {
            result.map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn source(&self, commands: &[Command], expected: &FieldValue) -> Option<FieldSource> {
        let tick = |command: usize| commands[command].tick.max(0);
        let location = |command, child| MessageLocation {
            command,
            child,
            tick: tick(command),
        };
        self.trace
            .borrow()
            .source
            .as_ref()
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
    path: Vec<u16>,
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
        .is_some_and(|current| current.reusable(handle, &path, stop_command));
    if !reuse {
        *cursor = Some(FieldCursor::start(
            file.clone(),
            handle,
            path.clone(),
            stop_command,
        )?);
    }
    let cursor = cursor.as_mut().expect("field cursor");
    cursor.advance_to(stop_command)?;
    Ok(cursor.source(commands, expected))
}
