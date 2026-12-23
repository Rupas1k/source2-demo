use source2_demo::prelude::*;
use std::io::BufReader;

fields! {
    LifeFields {
        life_state: i32 = "m_lifeState",
    }
}

fields! {
    HeroFields {
        health: i32 = "m_iHealth",
    }
}

#[derive(Default)]
struct HeroHealth;

#[observer]
#[track_fields(
    class = starts_with("CDOTA_Unit_Hero_"),
    fields = LifeFields
)]
impl HeroHealth {
    // Capture only updates to living heroes. This reads the state before the batch.
    #[should_capture_entity_fields]
    fn alive(&self, event: EntityEvents, entity: &Entity) -> bool {
        if event != EntityEvents::Updated {
            return false;
        }
        LifeFields::get(entity).life_state() == Some(0)
    }

    // The descriptor adds health to the selection automatically.
    #[on_field_update(
        class = starts_with("CDOTA_Unit_Hero_"),
        field = HeroFields::health
    )]
    fn health(
        &mut self,
        ctx: &Context,
        entity: &Entity,
        update: &EntityFieldUpdate,
    ) -> ObserverResult {
        if let Some(before) = &update.before {
            println!(
                "{} {} #{}: {:?} -> {:?}",
                ctx.tick(),
                entity.class().name(),
                entity.index(),
                before,
                update.after
            );
        }
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    let path = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Usage: field-updates <demofile>"))?;
    let mut parser = Parser::from_reader(BufReader::new(std::fs::File::open(path)?))?;
    parser.register_observer::<HeroHealth>();
    parser.run_to_end()?;
    Ok(())
}
