use source2_demo::prelude::*;
use std::io::BufReader;

#[derive(Default)]
struct HeroHealth;

#[observer]
#[track_field(
    class = starts_with("CDOTA_Unit_Hero_"),
    field = "m_lifeState"
)]
impl HeroHealth {
    // Capture only updates to living heroes. This reads the state before the batch.
    #[should_capture_entity_fields]
    fn alive(&self, event: EntityEvents, entity: &Entity) -> bool {
        event == EntityEvents::Updated && try_property!(entity, i32, "m_lifeState") == Some(0)
    }

    // The callback adds health to the selection automatically.
    #[on_field_update(
        class = starts_with("CDOTA_Unit_Hero_"),
        field = ends_with("m_iHealth")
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
