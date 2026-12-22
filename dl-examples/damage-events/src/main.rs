use source2_demo::prelude::*;
use source2_demo::proto::*;
use std::io::BufReader;

fields! {
    NameFields {
        name_index: usize = "m_pEntity.m_nameStringableIndex",
    }
}

#[derive(Default)]
struct DamageEvents {
    names: std::collections::HashMap<i32, NameFields>,
}

#[observer]
#[track_fields(NameFields)]
#[uses_string_tables]
impl DamageEvents {
    fn get_entity_name(&mut self, ctx: &Context, index: usize) -> anyhow::Result<String> {
        let entity = ctx.entities().get_by_index(index)?;
        let class = entity.class();
        let fields = self
            .names
            .entry(class.id())
            .or_insert_with(|| NameFields::new(class));
        let index = fields
            .name_index(entity)
            .ok_or_else(|| anyhow::anyhow!("missing entity name index"))?;
        let names = ctx.string_tables().get_by_name("EntityNames")?;
        Ok(names.get_row(index)?.key().to_string())
    }

    #[on_message]
    fn damage(&mut self, ctx: &Context, msg: CCitadelUserMessageDamage) -> ObserverResult {
        // ???
        if msg.r#type() == 0 {
            return Ok(());
        }

        let victim_class = ctx
            .entities()
            .get_by_handle(msg.entindex_victim() as usize)?
            .class()
            .name();

        let attacker_class = ctx
            .entities()
            .get_by_handle(msg.entindex_attacker() as usize)?
            .class()
            .name();

        if victim_class != "CCitadelPlayerPawn" || attacker_class != "CCitadelPlayerPawn" {
            return Ok(());
        }

        println!(
            "{:06}: {} damaged {} for {}{} {} ({}/{})",
            ctx.tick(),
            self.get_entity_name(ctx, msg.entindex_attacker() as usize)?,
            self.get_entity_name(ctx, msg.entindex_victim() as usize)?,
            msg.damage(),
            if msg.damage_absorbed() > 0.0 {
                format!(
                    "({} absorbed ({}/{}))",
                    msg.damage_absorbed(),
                    msg.victim_shield_new(),
                    msg.victim_shield_max()
                )
            } else {
                "".to_string()
            },
            if msg.entindex_ability() >= 0 && msg.entindex_ability() <= 16384 {
                format!(
                    "with {}",
                    self.get_entity_name(ctx, msg.entindex_ability() as usize)?
                )
            } else {
                "".to_string()
            },
            msg.victim_health_new(),
            msg.victim_health_max(),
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

    parser.register_observer::<DamageEvents>();

    let start = std::time::Instant::now();
    parser.run_to_end()?;
    println!("Elapsed: {:?}", start.elapsed());

    Ok(())
}
