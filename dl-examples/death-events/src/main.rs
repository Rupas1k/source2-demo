use source2_demo::prelude::*;
use std::io::BufReader;

#[derive(Default)]
struct DeathEvents {
    names: std::collections::HashMap<i32, NameFields>,
}

fields! {
    NameFields {
        name_index: usize = "m_pEntity.m_nameStringableIndex",
    }
}

#[observer]
#[track_field(fields = NameFields)]
#[uses_game_events]
#[uses_string_tables]
impl DeathEvents {
    fn get_hero_name(&mut self, ctx: &Context, handle: usize) -> anyhow::Result<String> {
        let entity = ctx.entities().get_by_handle(handle)?;
        let class = entity.class();
        let fields = self
            .names
            .entry(class.id())
            .or_insert_with(|| NameFields::new(class));
        let index = fields
            .name_index(entity)
            .ok_or_else(|| anyhow::anyhow!("missing hero name index"))?;
        let names = ctx.string_tables().get_by_name("EntityNames")?;
        Ok(names.get_row(index)?.key().to_string())
    }

    #[on_game_event(name = "player_death")]
    fn x(&mut self, ctx: &Context, msg: &GameEvent) -> ObserverResult {
        let victim: i32 = msg.get_value("userid_pawn")?.try_into()?;
        let attacker: i32 = msg.get_value("attacker_pawn")?.try_into()?;
        println!(
            "{:06}: {} killed {}",
            ctx.tick(),
            self.get_hero_name(ctx, attacker as usize)
                .unwrap_or("unknown".to_string()),
            self.get_hero_name(ctx, victim as usize)?
        );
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

    parser.register_observer::<DeathEvents>();

    let start = std::time::Instant::now();
    parser.run_to_end()?;
    println!("Elapsed: {:?}", start.elapsed());

    Ok(())
}
