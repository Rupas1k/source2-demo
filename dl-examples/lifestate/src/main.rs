use source2_demo::prelude::*;
use std::collections::HashMap;
use std::io::BufReader;
use std::io::Write;

fields! {
    LifeFields {
        life_state: i32 = "m_lifeState",
    }
}

struct LifeState {
    fields: Vec<Option<LifeFields>>,
    current_life_state: HashMap<u32, i32>,
    output: Box<dyn Write>,
}

impl Default for LifeState {
    fn default() -> Self {
        LifeState {
            fields: Vec::new(),
            current_life_state: HashMap::default(),
            output: Box::new(std::io::stdout()),
        }
    }
}

#[observer]
#[track_fields(LifeFields)]
impl LifeState {
    #[on_entity]
    fn handle_entities(&mut self, ctx: &Context, entity: &Entity) -> ObserverResult {
        let class = entity.class();
        let id = class.id() as usize;
        if id >= self.fields.len() {
            self.fields.resize_with(id + 1, || None);
        }
        let fields = self.fields[id].get_or_insert_with(|| LifeFields::new(class));
        if let Some(new_state) = fields.life_state(entity) {
            let old_state: i32 = *self.current_life_state.get(&entity.index()).unwrap_or(&2);
            if old_state != new_state {
                match new_state {
                    0 => {
                        writeln!(
                            self.output,
                            "{:06}: {} at index {} has spawned",
                            ctx.tick(),
                            entity.class().name(),
                            entity.index()
                        )?;
                        self.current_life_state.insert(entity.index(), new_state);
                    }
                    1 => {
                        writeln!(
                            self.output,
                            "{:06}: {} at index {} has died",
                            ctx.tick(),
                            entity.class().name(),
                            entity.index()
                        )?;
                        self.current_life_state.insert(entity.index(), new_state);
                    }
                    2 => {
                        self.current_life_state.remove(&entity.index());
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    let Some(filepath) = args.get(1) else {
        eprintln!("Usage: {} <demofile>", args[0]);
        return Ok(());
    };

    let input = BufReader::new(std::fs::File::open(filepath)?);
    let mut parser = Parser::from_reader(input)?;

    parser.register_observer::<LifeState>();

    let start = std::time::Instant::now();
    parser.run_to_end()?;
    println!("Elapsed: {:?}", start.elapsed());

    Ok(())
}
