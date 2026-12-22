use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use hashbrown::HashMap;

use source2_demo::prelude::*;
use source2_demo::proto::DotaCombatlogTypes;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum WardClass {
    Observer,
    Sentry,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub enum WardEvent {
    Placed,
    Killed(Box<str>),
    Expired,
}

impl WardClass {
    fn from_target_name(value: &str) -> Option<Self> {
        match value {
            "npc_dota_observer_wards" => Some(WardClass::Observer),
            "npc_dota_sentry_wards" => Some(WardClass::Sentry),
            _ => None,
        }
    }

    fn from_class_name(value: &str) -> Option<Self> {
        match value {
            "CDOTA_NPC_Observer_Ward" => Some(WardClass::Observer),
            "CDOTA_NPC_Observer_Ward_TrueSight" => Some(WardClass::Sentry),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct PendingEvent {
    entity_idx: u32,
    life_state: i32,
}

pub struct Wards {
    pending_events: VecDeque<PendingEvent>,
    life_fields: HashMap<i32, FieldHandle<i32>>,
    current_life_state: HashMap<u32, i32>,
    killers: HashMap<WardClass, VecDeque<Box<str>>>,
    observers: Vec<Rc<RefCell<dyn WardsObserver + 'static>>>,
}

impl Wards {
    pub fn register_observer<T: WardsObserver + 'static>(&mut self, obs: Rc<RefCell<T>>) {
        self.observers.push(obs as Rc<RefCell<dyn WardsObserver>>)
    }
}

impl Default for Wards {
    fn default() -> Self {
        let mut killers = HashMap::default();
        killers.insert(WardClass::Observer, VecDeque::new());
        killers.insert(WardClass::Sentry, VecDeque::new());

        Wards {
            pending_events: Default::default(),
            life_fields: HashMap::default(),
            current_life_state: HashMap::default(),
            killers,
            observers: Vec::new(),
        }
    }
}

#[allow(unused_variables)]
#[observer]
#[track_field(
    class = starts_with("CDOTA_NPC_Observer_Ward"),
    field = "m_lifeState"
)]
#[uses_combat_log]
impl Wards {
    #[on_tick_end]
    fn on_tick_end(&mut self, ctx: &Context) -> ObserverResult {
        while let Some(ev) = self.pending_events.pop_front() {
            let old_state = *self.current_life_state.get(&ev.entity_idx).unwrap_or(&2);
            let new_state = ev.life_state;

            let ward_class = WardClass::from_class_name(ctx.entities().get_by_index(ev.entity_idx as usize)?.class().name()).unwrap();

            let event = |event: WardEvent| -> ObserverResult {
                self.observers.iter().try_for_each(|obs| {
                    obs.borrow_mut()
                        .on_ward(ctx, ward_class, event.clone(), ctx.entities().get_by_index(ev.entity_idx as usize)?)
                })
            };

            if old_state != new_state {
                self.current_life_state.insert(ev.entity_idx, new_state);
                // created
                if new_state == 0 {
                    event(WardEvent::Placed)?;
                }
                // killed / expired
                if new_state == 1 {
                    if let Some(killer) = self.killers.get_mut(&ward_class).unwrap().pop_front() {
                        event(WardEvent::Killed(killer.clone()))?;
                    } else {
                        event(WardEvent::Expired)?;
                    }
                }
            }
        }
        Ok(())
    }

    #[on_entity(class = any("CDOTA_NPC_Observer_Ward", "CDOTA_NPC_Observer_Ward_TrueSight"))]
    fn on_entity(&mut self, ctx: &Context, event: EntityEvents, entity: &Entity) -> ObserverResult {
        match event {
            EntityEvents::Created | EntityEvents::Updated => {
                let class = entity.class();
                let field = match self.life_fields.entry(class.id()) {
                    hashbrown::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    hashbrown::hash_map::Entry::Vacant(entry) => entry.insert(class.field("m_lifeState")?),
                };
                self.pending_events.push_back(PendingEvent {
                    entity_idx: entity.index(),
                    life_state: entity.get(field).ok_or_else(|| anyhow::anyhow!("missing m_lifeState"))?,
                });
            }
            EntityEvents::Deleted => {
                self.current_life_state.remove(&entity.index());
            }
        }

        Ok(())
    }

    #[on_combat_log]
    fn on_combat_log(&mut self, ctx: &Context, combat_log: &CombatLogEntry) -> ObserverResult {
        let Ok(target_name) = combat_log.target_name() else {
            return Ok(());
        };

        let Some(ward_class) = WardClass::from_target_name(target_name) else {
            return Ok(());
        };

        if combat_log.r#type() == DotaCombatlogTypes::DotaCombatlogDeath {
            if let Ok(killer) = combat_log.damage_source_name() {
                self.killers.get_mut(&ward_class).unwrap().push_back(killer.into());
            }
        }
        Ok(())
    }
}

#[allow(unused_variables)]
pub trait WardsObserver {
    fn on_ward(&mut self, ctx: &Context, ward_class: WardClass, event: WardEvent, ward: &Entity) -> ObserverResult {
        Ok(())
    }
}
