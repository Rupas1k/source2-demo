// https://github.com/odota/parser/blob/master/src/main/java/opendota/Parse.java
// Raw-event behavior checked against upstream ace1163 (2026-12-16).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufReader, BufWriter, Write};
use std::rc::Rc;

use anyhow::{Context as _, Result, bail};
use hashbrown::HashMap;
use serde::{Deserialize, Serialize};

use source2_demo::prelude::*;
use source2_demo::proto::*;

mod combat_log;
mod fields;
mod game_time;
mod wards;

use crate::fields::*;
use crate::game_time::*;
use crate::wards::*;

#[serde_with::skip_serializing_none]
#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Entry {
    pub time: f32,
    pub r#type: Option<String>,
    pub team: Option<i32>,
    pub unit: Option<String>,
    pub key: Option<String>,
    pub value: Option<i32>,
    pub slot: Option<i32>,
    pub tick: Option<u32>,
    pub assist_slots: Option<Vec<i32>>,
    pub player_slot: Option<i32>,
    pub player1: Option<i32>,
    pub player2: Option<i32>,
    pub attackername: Option<String>,
    pub targetname: Option<String>,
    pub sourcename: Option<String>,
    pub targetsourcename: Option<String>,
    pub attackerhero: Option<bool>,
    pub targethero: Option<bool>,
    pub attackerillusion: Option<bool>,
    pub targetillusion: Option<bool>,
    pub abilitylevel: Option<u32>,
    pub inflictor: Option<String>,
    pub gold_reason: Option<u32>,
    pub xp_reason: Option<u32>,
    pub valuename: Option<String>,
    pub gold: Option<u32>,
    pub lh: Option<u32>,
    pub xp: Option<u32>,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub z: Option<f32>,
    pub stuns: Option<f32>,
    pub hero_damage: Option<i32>,
    pub tower_damage: Option<i32>,
    pub hero_id: Option<i32>,
    pub itemslot: Option<u32>,
    pub charges: Option<u32>,
    pub secondary_charges: Option<u32>,
    pub life_state: Option<u32>,
    pub level: Option<u32>,
    pub kills: Option<u32>,
    pub deaths: Option<u32>,
    pub assists: Option<u32>,
    pub denies: Option<u32>,
    pub entityleft: Option<bool>,
    pub ehandle: Option<u32>,
    pub obs_placed: Option<u32>,
    pub sen_placed: Option<u32>,
    pub creeps_stacked: Option<u32>,
    pub camps_stacked: Option<u32>,
    pub rune_pickups: Option<u32>,
    pub repicked: Option<bool>,
    pub randomed: Option<bool>,
    pub pred_vict: Option<bool>,
    pub stun_duration: Option<f32>,
    pub slow_duration: Option<f32>,
    pub tracked_death: Option<bool>,
    pub greevils_greed_stack: Option<u32>,
    pub tracked_sourcename: Option<String>,
    pub firstblood_claimed: Option<i32>,
    pub teamfight_participation: Option<f32>,
    pub towers_killed: Option<u32>,
    pub roshans_killed: Option<u32>,
    pub observers_placed: Option<u32>,
    pub draft_order: Option<u32>,
    pub pick: Option<bool>,
    pub draft_active_team: Option<u32>,
    pub draft_extime0: Option<u32>,
    pub draft_extime1: Option<u32>,
    pub networth: Option<u32>,
    pub stage: Option<u32>,
    pub variant: Option<i32>,
    pub facet_hero_id: Option<i32>,
    #[serde(skip_serializing)]
    pub hero_inventory: Option<Vec<Item>>,
    #[serde(rename = "isNeutralActiveDrop")]
    pub is_neutral_active_drop: Option<bool>,
    #[serde(rename = "isNeutralPassiveDrop")]
    pub is_neutral_passive_drop: Option<bool>,
}

impl Entry {
    pub fn new(time: f32) -> Self {
        Entry { time, ..Default::default() }
    }
}

fn upper_camel_to_screaming_snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    let mut prev: Option<char> = None;
    let mut chars = name.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_ascii_uppercase() {
            let next_is_lower = chars.peek().is_some_and(|next| next.is_ascii_lowercase());
            let needs_separator =
                prev.is_some_and(|prev| prev.is_ascii_lowercase() || prev.is_ascii_digit() || (prev.is_ascii_uppercase() && next_is_lower));

            if needs_separator {
                out.push('_');
            }
            out.push(ch);
        } else {
            out.push(ch.to_ascii_uppercase());
        }
        prev = Some(ch);
    }

    out
}

fn debug_name_to_screaming_snake(value: impl std::fmt::Debug) -> String {
    upper_camel_to_screaming_snake(&format!("{value:?}"))
}

#[derive(Default, Serialize, Deserialize, Debug)]
pub struct Item {
    id: String,
    slot: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_charges: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_secondary_charges: Option<u32>,
}

#[derive(Default)]
struct Ability {
    id: String,
    level: u32,
}

const COUNTER_KINDS: [&str; 3] = ["assist_tick", "death_tick", "kill_tick"];

fn assist_slots(players: &[i32], assists: &[i32]) -> Option<Vec<i32>> {
    let slots: Vec<_> = assists
        .iter()
        .filter_map(|id| players.iter().position(|player| player == id))
        .map(|slot| slot as i32)
        .collect();
    (!slots.is_empty()).then_some(slots)
}

#[derive(Default)]
struct PlayerCounters {
    last: [Option<i32>; 3],
}

impl PlayerCounters {
    fn record(&mut self, values: [Option<i32>; 3]) -> [Option<i32>; 3] {
        std::array::from_fn(|i| {
            let value = values[i]?;
            let previous = self.last[i].replace(value)?;
            (value > previous).then(|| value - previous)
        })
    }
}

#[derive(Default)]
struct App {
    players: Singleton,
    radiant: Singleton,
    dire: Singleton,
    output: Option<BufWriter<std::io::Stdout>>,
    epilogue: bool,
    combat_log: combat_log::CombatLogAnnotations,
    game_time: Rc<RefCell<GameTime>>,
    time: i32,
    next_interval: i32,
    valid_indices: [i32; 10],
    init: bool,
    counters: Vec<PlayerCounters>,
    player_fields: ClassFields<PlayerFields>,
    team_fields: ClassFields<TeamFields>,
    positions: ClassFields<PositionFields>,
    draft_fields: ClassFields<DraftFields>,
    clock_fields: ClassFields<ClockFields>,
    equipment: ClassFields<EquipmentFields>,
    owners: ClassFields<OwnerFields>,
    drops: ClassFields<DropFields>,
    wards: ClassFields<WardFields>,
    hero_fields: ClassFields<HeroFields>,
    start_time: f32,
    name_to_slot: HashMap<String, i32>,
    abilities_tracking: HashMap<String, HashMap<String, u32>>,
    slot_to_players_slot: HashMap<i32, i32>,
    steam_id_to_player_slot: HashMap<u64, i32>,
    cosmetics_map: HashMap<i32, i32>,
    dota_plus_xp_map: HashMap<i32, i32>,
    ping_count: i32,
    draft_order_processed: [bool; 24],
    order: u8,
    is_draft_start_time_processed: bool,
    is_dota_plus_processed: bool,
    post_game: bool,
    is_player_starting_items_written: [bool; 10],
    class_to_combat_log: HashMap<String, String>,
    log_buffer: VecDeque<Entry>,
    was_paused: bool,
    pause_start_time: i32,
    pause_start_game_time: i32,
}

impl App {
    pub fn output(&mut self, e: Entry) -> ObserverResult {
        if self.start_time == 0.0 && !self.epilogue {
            self.log_buffer.push_back(e);
        } else {
            self.write_entry(e)?;
        }
        Ok(())
    }

    fn write_entry(&mut self, mut e: Entry) -> ObserverResult {
        e.time = (e.time - self.start_time).floor();
        let output = self.output.as_mut().ok_or_else(|| anyhow::anyhow!("output writer not initialized"))?;
        serde_json::to_writer(&mut *output, &e)?;
        output.write_all(b"\n")?;
        Ok(())
    }

    pub fn flush_log_buffer(&mut self) -> ObserverResult {
        while let Some(e) = self.log_buffer.pop_front() {
            self.write_entry(e)?
        }
        Ok(())
    }

    pub fn flush_writer(&mut self) -> ObserverResult {
        if let Some(output) = self.output.as_mut() {
            output.flush()?;
        }
        Ok(())
    }

    pub fn time(&self, _ctx: &Context) -> Result<f32> {
        Ok(self.time as f32)
    }

    fn update_time(&mut self, ctx: &Context) {
        if let Ok(tick) = self.game_time.borrow().tick(ctx) {
            self.time = (tick as f32 / 30.0).round() as i32;
        }
    }

    fn precise_location(cell: u8, vec: Option<f32>) -> Option<f32> {
        vec.filter(|v| v.is_finite()).map(|v| (cell as f32 * 128.0 + v) / 128.0)
    }

    fn get_player_slot(&mut self, e: &Entity) -> Result<i32> {
        let owner = self.owners.get(e.class());
        let player_slot: i32 = if let Some(x) = owner.player_id(e) {
            x
        } else if let Some(x) = owner.legacy_player_id(e) {
            x
        } else if let Some(x) = owner.player_owner_id(e) {
            x
        } else {
            bail!("No player ID found.");
        };
        Ok(player_slot >> 1)
    }

    fn get_hero_item(equipment: &mut ClassFields<EquipmentFields>, ctx: &Context, hero: &Entity, idx: u8, item_handle: usize) -> Result<Item> {
        let entity_names = ctx.string_tables().get_by_name("EntityNames")?;

        if item_handle == 0xFFFFFF {
            bail!("{} slot is empty for {}", idx, hero.class().name())
        }

        let item_entity = ctx.entities().get_by_handle(item_handle)?;
        let equipment = equipment.get(item_entity.class());
        let item_name_idx: usize = equipment
            .name_string_table_index(item_entity)
            .or_else(|| equipment.name_stringable_index(item_entity))
            .ok_or_else(|| anyhow::anyhow!("No item name string table index for {}", item_entity.class().name()))?;
        let item_name = entity_names.get_row(item_name_idx)?.key();
        let num_charges = equipment.current_charges(item_entity).context("m_iCurrentCharges")?;
        let num_secondary_charges = equipment.secondary_charges(item_entity).context("m_iSecondaryCharges")?;

        Ok(Item {
            id: item_name.into(),
            slot: idx,
            num_charges: (num_charges != 0).then_some(num_charges),
            num_secondary_charges: (num_secondary_charges != 0).then_some(num_secondary_charges),
        })
    }

    fn get_hero_inventory(&mut self, ctx: &Context, hero: &Entity) -> Vec<Item> {
        let fields = self.hero_fields.get(hero.class());
        (0..8)
            .filter_map(|i| {
                let handle = fields.items(hero, i)?;
                Self::get_hero_item(&mut self.equipment, ctx, hero, i as u8, handle).ok()
            })
            .collect()
    }

    fn get_hero_abilities(&mut self, ctx: &Context, hero: &Entity) -> Vec<Ability> {
        let fields = self.hero_fields.get(hero.class());
        (0..32)
            .filter_map(|i| {
                let handle = fields.abilities(hero, i).or_else(|| fields.legacy_abilities(hero, i))?;
                Self::get_hero_ability(&mut self.equipment, ctx, hero, i, handle).ok()
            })
            .collect()
    }

    fn get_hero_ability(
        equipment: &mut ClassFields<EquipmentFields>,
        ctx: &Context,
        hero: &Entity,
        idx: usize,
        ability_handle: usize,
    ) -> Result<Ability> {
        let entity_names = ctx.string_tables().get_by_name("EntityNames")?;
        if ability_handle == 0xFFFFFF {
            bail!("{} ability doesn't exist for {}", idx, hero.class().name());
        }

        let ability_entity = ctx.entities().get_by_handle(ability_handle)?;
        let equipment = equipment.get(ability_entity.class());
        let ability_name_idx: usize = equipment
            .name_string_table_index(ability_entity)
            .or_else(|| equipment.name_stringable_index(ability_entity))
            .ok_or_else(|| anyhow::anyhow!("No ability name string table index for {}", ability_entity.class().name()))?;
        let ability_name = entity_names.get_row(ability_name_idx)?.key();

        Ok(Ability {
            id: ability_name.into(),
            level: equipment.level(ability_entity).context("m_iLevel")?,
        })
    }
}

#[observer]
#[track_fields(class = "CDOTA_PlayerResource", fields = PlayerFields)]
#[track_fields(class = any("CDOTA_DataRadiant", "CDOTA_DataDire"), fields = TeamFields)]
#[track_fields(class = "CDOTAGamerulesProxy", fields = DraftFields)]
#[track_fields(OwnerFields)]
#[track_fields(class = starts_with("CDOTA_Unit_Hero_"), fields = HeroFields)]
#[track_fields(class = starts_with("CDOTA_Unit_Hero_"), fields = PositionFields)]
#[track_fields(class = starts_with("CDOTA_NPC_Observer_Ward"), fields = WardFields)]
#[track_fields(
    class = any("CDOTABaseAbility", starts_with("CDOTA_Ability"), "CDOTA_Item", "CDOTAItem", starts_with("CDOTA_Item_")),
    fields = EquipmentFields
)]
#[track_fields(
    class = any("CDOTAWearableItem", "CDOTA_Item", "CDOTAItem", starts_with("CDOTA_Item_")),
    fields = DropFields
)]
#[uses_combat_log]
impl App {
    #[on_message]
    fn handle_demo_cmd(&mut self, ctx: &Context, file_info: CDemoFileInfo) -> ObserverResult {
        let mut cosmetics_entry = Entry::new(self.time(ctx)?);
        cosmetics_entry.r#type = "cosmetics".to_string().into();
        cosmetics_entry.key = serde_json::to_string(&self.cosmetics_map)?.into();
        self.output(cosmetics_entry)?;

        let mut dota_plus_entry = Entry::new(self.time(ctx)?);
        dota_plus_entry.r#type = "dotaplus".to_string().into();
        dota_plus_entry.key = serde_json::to_string(&self.dota_plus_xp_map)?.into();
        self.output(dota_plus_entry)?;

        let mut epilogue_entry = Entry::new(self.time(ctx)?);
        epilogue_entry.r#type = "epilogue".to_string().into();
        epilogue_entry.key = serde_json::to_string(&file_info)?.into();
        self.output(epilogue_entry)?;

        self.epilogue = true;
        self.flush_log_buffer()?;
        Ok(())
    }

    #[on_message]
    fn handle_unit_order(&mut self, ctx: &Context, order: CDotaUserMsgSpectatorPlayerUnitOrders) -> ObserverResult {
        if self.time(ctx).is_err() {
            return Ok(());
        }

        let mut entry = Entry::new(self.time(ctx)?);
        if let Ok(entity) = ctx.entities().get_by_index(order.entindex() as usize) {
            entry.r#type = "actions".to_string().into();
            entry.slot = self.get_player_slot(entity).ok();
            entry.key = order.order_type().to_string().into();
            self.output(entry)?;
        }

        Ok(())
    }

    #[on_message]
    fn handle_ping(&mut self, ctx: &Context, location_ping: CDotaUserMsgLocationPing) -> ObserverResult {
        self.ping_count += 1;
        if self.ping_count > 10000 {
            return Ok(());
        }

        let mut entry = Entry::new(self.time(ctx)?);
        entry.r#type = "pings".to_string().into();
        entry.slot = location_ping.player_id().into();

        self.output(entry)?;

        Ok(())
    }

    #[on_tick_start]
    fn track_counters(&mut self, ctx: &Context) -> ObserverResult {
        if self.counters.is_empty() {
            return Ok(());
        }
        let Ok(resource) = self.players.get(ctx, "CDOTA_PlayerResource") else {
            return Ok(());
        };
        for slot in 0..self.counters.len() {
            let index = self.valid_indices[slot] as usize;
            let values = {
                let players = self.player_fields.get(resource.class());
                [
                    players.assists(resource, index).map(|value| value as i32),
                    players.deaths(resource, index).map(|value| value as i32),
                    players.kills(resource, index).map(|value| value as i32),
                ]
            };
            let increases = self.counters[slot].record(values);
            for (kind, increase) in COUNTER_KINDS.into_iter().zip(increases) {
                if let Some(value) = increase {
                    let mut entry = Entry::new(self.time as f32);
                    entry.r#type = Some(kind.into());
                    entry.slot = Some(slot as i32);
                    entry.value = Some(value);
                    entry.tick = Some(ctx.tick());
                    self.output(entry)?;
                }
            }
        }
        Ok(())
    }

    #[on_tick_start]
    fn draft(&mut self, ctx: &Context) -> ObserverResult {
        let Ok(grp) = self.game_time.borrow().rules(ctx) else {
            return Ok(());
        };
        self.update_time(ctx);

        let draft_stage: i32 = {
            let draft = self.draft_fields.get(grp.class());
            draft.game_state(grp).context("m_pGameRules.m_nGameState")?
        };
        if draft_stage == 2 {
            if !self.is_draft_start_time_processed {
                let x: u64 = {
                    let draft = self.draft_fields.get(grp.class());
                    draft.player_ids_in_control(grp).context("m_pGameRules.m_iPlayerIDsInControl")?
                };
                if x != 0 {
                    let mut entry = Entry::new(self.time(ctx)?);
                    entry.r#type = "draft_start".to_string().into();
                    self.output(entry)?;
                    self.is_draft_start_time_processed = true;
                }
            }

            for i in 0..24 {
                let hero_id = {
                    let draft = self.draft_fields.get(grp.class());
                    match i {
                        0..=9 => draft.ban(grp, i).context("missing ban")?,
                        10..=13 => draft.ban(grp, i).unwrap_or_default(),
                        _ => draft.pick(grp, i - 14).context("missing pick")?,
                    }
                };
                if hero_id > 0 && !self.draft_order_processed[i] {
                    let (extime0, extime1, active_team) = {
                        let draft = self.draft_fields.get(grp.class());
                        (
                            draft.extra_time(grp, 0).context("missing radiant extra time")?,
                            draft.extra_time(grp, 1).context("missing dire extra time")?,
                            draft.active_team(grp),
                        )
                    };

                    let mut entry = Entry::new(self.time(ctx)?);
                    entry.r#type = "draft_timings".to_string().into();
                    entry.draft_order = u32::from(self.order + 1).into();
                    entry.pick = (i >= 14).into();
                    entry.hero_id = hero_id.into();
                    entry.draft_extime0 = (extime0.round() as u32).into();
                    entry.draft_extime1 = (extime1.round() as u32).into();
                    entry.draft_active_team = active_team;
                    self.output(entry)?;

                    self.order += 1;
                    self.draft_order_processed[i] = true;
                }
            }
        }

        if self.next_interval == 0 {
            self.next_interval = self.time(ctx)? as i32;
        }

        Ok(())
    }

    #[on_tick_start]
    fn tick_start(&mut self, ctx: &Context) -> ObserverResult {
        self.update_time(ctx);

        let Ok(pr) = self.players.get(ctx, "CDOTA_PlayerResource") else {
            return Ok(());
        };

        let rules = self.game_time.borrow().rules(ctx);
        if let Ok(game_rules) = rules {
            let (is_paused, time_tick) = {
                let clock = self.clock_fields.get(game_rules.class());
                let is_paused: bool = clock.game_paused(game_rules).context("m_pGameRules.m_bGamePaused")?;
                let time_tick: i32 = if is_paused {
                    clock.pause_start_tick(game_rules).context("m_pGameRules.m_nPauseStartTick")?
                } else {
                    ctx.net_tick() as i32
                };
                (is_paused, time_tick)
            };

            if is_paused && !self.was_paused {
                self.pause_start_time = time_tick;
                self.pause_start_game_time = self.time(ctx)? as i32;
                self.was_paused = true;
            } else if !is_paused && self.was_paused {
                let pause_duration = ((time_tick - self.pause_start_time) as f32 / 30.0).round() as u32;
                if pause_duration > 0 {
                    let mut entry = Entry::new(self.pause_start_game_time as f32);
                    entry.r#type = "game_paused".to_string().into();
                    entry.key = "pause_duration".to_string().into();
                    entry.value = (pause_duration as i32).into();
                    self.output(entry)?;
                }
                self.was_paused = false;
            }
        }

        if !self.init {
            let mut added = 0;
            let mut i = 0;
            let mut waiting_for_draft_players = false;
            let mut player_entries = VecDeque::<Entry>::new();
            let players = self.player_fields.get(pr.class());
            while added < 10 && i < 30 {
                let Some(player_team) = players.player_team(pr, i as usize) else {
                    i += 1;
                    continue;
                };
                let Some(team_slot) = players.team_slot(pr, i as usize) else {
                    i += 1;
                    continue;
                };
                let Some(steam_id) = players.player_steam_id(pr, i as usize) else {
                    i += 1;
                    continue;
                };
                if player_team == 2 || player_team == 3 {
                    let mut entry = Entry::new(self.time(ctx)?);
                    entry.r#type = "player_slot".to_string().into();
                    entry.key = added.to_string().into();
                    entry.value = (if player_team == 2 { 0 } else { 128 } + team_slot).into();

                    self.valid_indices[added as usize] = i;
                    added += 1;
                    self.slot_to_players_slot.insert(added - 1, entry.value.unwrap());
                    self.steam_id_to_player_slot.insert(steam_id, entry.value.unwrap());
                    player_entries.push_back(entry);
                }
                if player_team == 14 {
                    waiting_for_draft_players = true;
                    break;
                }
                i += 1;
            }
            drop(players);
            if !waiting_for_draft_players {
                while let Some(e) = player_entries.pop_front() {
                    self.output(e)?;
                }
                self.counters.resize_with(added as usize, PlayerCounters::default);
                self.init = true;
            }
        }

        if self.init && !self.post_game && self.time(ctx)? as i32 >= self.next_interval {
            let rules = self.game_time.borrow().rules(ctx)?;
            let stage = self.draft_fields.get(rules.class()).stage(rules);
            for i in 0..10 {
                let now = self.time(ctx)?;
                let valid_index = self.valid_indices[i as usize] as usize;
                let mut entry = Entry::new(now);
                let hero_id;
                let hero_handle;
                let team_slot;

                {
                    let players = self.player_fields.get(pr.class());
                    hero_id = players
                        .selected_hero_id(pr, valid_index)
                        .context("m_vecPlayerTeamData.*.m_nSelectedHeroID")?;
                    hero_handle = players
                        .selected_hero(pr, valid_index)
                        .context("m_vecPlayerTeamData.*.m_hSelectedHero")?;
                    let player_team: i32 = players
                        .player_team(pr, valid_index)
                        .context("m_vecPlayerData.*.m_iPlayerTeam")?;
                    team_slot = players
                        .team_slot(pr, valid_index)
                        .context("m_vecPlayerTeamData.*.m_iTeamSlot")?;
                    let mut variant: Option<i32> = players.selected_hero_variant(pr, valid_index);
                    let mut facet_hero_id = None;

                    let data_team = if player_team == 2 {
                        self.radiant.get(ctx, "CDOTA_DataRadiant")?
                    } else {
                        self.dire.get(ctx, "CDOTA_DataDire")?
                    };

                    let team = self.team_fields.get(data_team.class());
                    entry.r#type = "interval".to_string().into();
                    entry.slot = i.into();
                    entry.repicked = players.has_repicked(pr, valid_index);
                    entry.randomed = players.has_randomed(pr, valid_index);
                    entry.pred_vict = players.has_predicted_victory(pr, valid_index);
                    entry.firstblood_claimed = players.first_blood_claimed(pr, valid_index);
                    entry.teamfight_participation = players.team_fight_participation(pr, valid_index).filter(|x| x.is_finite());
                    entry.level = players.level(pr, valid_index);
                    entry.kills = players.kills(pr, valid_index);
                    entry.deaths = players.deaths(pr, valid_index);
                    entry.assists = players.assists(pr, valid_index);
                    let slot = team_slot as usize;
                    entry.denies = team.deny_count(data_team, slot);
                    entry.obs_placed = team.observer_wards_placed(data_team, slot);
                    entry.observers_placed = entry.obs_placed;
                    entry.sen_placed = team.sentry_wards_placed(data_team, slot);
                    entry.creeps_stacked = team.creeps_stacked(data_team, slot);
                    entry.camps_stacked = team.camps_stacked(data_team, slot);
                    entry.rune_pickups = team.rune_pickups(data_team, slot);
                    entry.towers_killed = team.tower_kills(data_team, slot);
                    entry.roshans_killed = team.roshan_kills(data_team, slot);
                    entry.hero_damage = team.hero_damage(data_team, slot).map(|damage| damage.round() as i32);
                    entry.networth = team.net_worth(data_team, slot);
                    entry.stage = stage;

                    if team_slot >= 0 {
                        entry.gold = team.total_earned_gold(data_team, slot);
                        entry.lh = team.last_hit_count(data_team, slot);
                        entry.xp = team.total_earned_xp(data_team, slot);
                        entry.stuns = team.stuns(data_team, slot).filter(|v| v.is_finite());
                        entry.tower_damage = team.tower_damage(data_team, slot).map(|damage| damage.round() as i32);

                        if let Ok(hero) = ctx.entities().get_by_handle(hero_handle) {
                            let position = self.positions.get(hero.class());
                            let cell_x = position.cell_x(hero);
                            let cell_y = position.cell_y(hero);
                            let vec_x = position.vec_x(hero);
                            let vec_y = position.vec_y(hero);
                            if let (Some(x), Some(y)) = (cell_x, cell_y) {
                                entry.x = Self::precise_location(x, vec_x);
                                entry.y = Self::precise_location(y, vec_y);
                            }
                            if let Some(facet_key) = position.hero_facet_key(hero) {
                                facet_hero_id = ((facet_key >> 32) as i32).into();
                                variant = ((facet_key & 0xFF) as i32).into();
                            }
                            entry.unit = hero.class().name().to_string().into();
                            entry.hero_id = hero_id.into();
                            entry.variant = variant;
                            entry.facet_hero_id = facet_hero_id;
                            entry.life_state = position.life_state(hero);
                        }
                    }
                }

                if team_slot >= 0 {
                    if let Ok(hero) = ctx.entities().get_by_handle(hero_handle) {
                        if hero_id > 0 {
                            let class = hero.class().name();

                            if !self.class_to_combat_log.contains_key(class) {
                                let name1 = "npc_dota_hero_".to_string() + &class["CDOTA_Unit_Hero_".len()..].to_lowercase();
                                let name2 = "npc_dota_hero".to_string()
                                    + &class["CDOTA_Unit_Hero_".len()..]
                                        .chars()
                                        .map(|c| {
                                            if c.is_ascii_uppercase() {
                                                format!("_{}", c.to_lowercase())
                                            } else {
                                                c.to_lowercase().to_string()
                                            }
                                        })
                                        .collect::<String>();
                                self.name_to_slot.insert(name1.clone(), i);
                                self.name_to_slot.insert(name2.clone(), i);
                                self.class_to_combat_log.insert(class.to_string(), name1);
                            }

                            let hero_name = self.class_to_combat_log[class].clone();

                            for ability in self.get_hero_abilities(ctx, hero) {
                                let levels = self.abilities_tracking.entry_ref(hero_name.as_str()).or_default();
                                if levels.get(&ability.id) != Some(&ability.level) {
                                    levels.insert(ability.id.clone(), ability.level);
                                    let mut entry = Entry::new(self.time(ctx)?);
                                    entry.r#type = upper_camel_to_screaming_snake("DotaAbilityLevel").into();
                                    entry.targetname = hero_name.clone().into();
                                    entry.valuename = ability.id.into();
                                    entry.abilitylevel = ability.level.into();
                                    self.output(entry)?;
                                }
                            }

                            let hero_inventory = self.get_hero_inventory(ctx, hero);
                            if self.time(ctx)? as i32 - self.start_time as i32 == 1 {
                                for item in &hero_inventory {
                                    let mut starting_items = Entry::new(self.time(ctx)?);
                                    starting_items.r#type = "STARTING_ITEM".to_string().into();
                                    starting_items.targetname = hero_name.clone().into();
                                    starting_items.valuename = item.id.clone().into();
                                    starting_items.slot = entry.slot;
                                    starting_items.value = (if entry.slot.unwrap() < 5 { 0 } else { 123 } + entry.slot.unwrap()).into();
                                    starting_items.itemslot = u32::from(item.slot).into();
                                    starting_items.charges = item.num_charges;
                                    starting_items.secondary_charges = item.num_secondary_charges;
                                    self.output(starting_items)?;
                                }
                            }

                            if !self.is_player_starting_items_written[entry.slot.unwrap() as usize] {
                                self.is_player_starting_items_written[entry.slot.unwrap() as usize] = true;
                                for item in &hero_inventory {
                                    let mut starting_items = Entry::new(self.time(ctx)?);
                                    starting_items.r#type = "DOTA_COMBATLOG_PURCHASE".to_string().into();
                                    starting_items.targetname = hero_name.clone().into();
                                    starting_items.valuename = item.id.clone().into();
                                    starting_items.slot = entry.slot;
                                    starting_items.value = (if entry.slot.unwrap() < 5 { 0 } else { 123 } + entry.slot.unwrap()).into();
                                    starting_items.charges = item.num_charges;
                                    self.output(starting_items)?;
                                }
                            }
                            entry.hero_inventory = hero_inventory.into();
                        }
                    }
                }
                self.output(entry)?;
            }
            self.next_interval += 1;
        }

        if self.post_game && !self.is_dota_plus_processed {
            let players = self.player_fields.get(pr.class());
            for i in 0..10 {
                let xp: i32 = players.selected_hero_badge_xp(pr, i as usize).unwrap_or_default();
                let steam_id: u64 = players.player_steam_id(pr, i as usize).context("m_vecPlayerData.*.m_iPlayerSteamID")?;
                if let Some(slot) = self.steam_id_to_player_slot.get(&steam_id) {
                    self.dota_plus_xp_map.insert(*slot, xp);
                }
            }
            self.is_dota_plus_processed = true;
        }

        Ok(())
    }

    #[on_entity(class = any("CDOTAWearableItem", starts_with("CDOTA_Item_")))]
    fn on_entity(&mut self, ctx: &Context, event: EntityEvents, entity: &Entity) -> ObserverResult {
        if event == EntityEvents::Created {
            let entity_name = entity.class().name();
            let (account_id, item_definition_idx, is_neutral_active_drop, is_neutral_passive_drop, neutral_drop_team) = {
                let drop_fields = self.drops.get(entity.class());
                (
                    drop_fields.account_id(entity),
                    drop_fields.item_definition_index(entity),
                    drop_fields.is_neutral_active_drop(entity),
                    drop_fields.is_neutral_passive_drop(entity),
                    drop_fields.neutral_drop_team(entity).unwrap_or_default(),
                )
            };
            if entity_name == "CDOTAWearableItem" {
                let account_id: u64 = account_id.context("m_iAccountID")?;
                let item_definition_idx: i32 = item_definition_idx.context("m_iItemDefinitionIndex")?;
                if account_id > 0 {
                    let account_id64: u64 = 76561197960265728 + account_id;
                    let player_slot: i32 = *self.steam_id_to_player_slot.get(&account_id64).unwrap_or(&0);
                    self.cosmetics_map.insert(item_definition_idx, player_slot);
                }
            } else if entity_name.starts_with("CDOTA_Item_Tier") && entity_name.ends_with("Token") {
                let mut entry = Entry::new(self.time(ctx)?);
                entry.r#type = "neutral_token".to_string().into();
                entry.slot = self.get_player_slot(entity).ok();
                entry.key = entity_name.strip_prefix("CDOTA_Item_").unwrap_or(entity_name).to_string().into();
                self.output(entry)?;
            } else if neutral_drop_team != 0 && (is_neutral_active_drop.unwrap_or_default() || is_neutral_passive_drop.unwrap_or_default()) {
                let mut entry = Entry::new(self.time(ctx)?);
                entry.r#type = "neutral_item_history".to_string().into();
                entry.slot = self.get_player_slot(entity).ok();
                entry.key = entity_name.strip_prefix("CDOTA_Item_").unwrap_or(entity_name).to_string().into();
                entry.is_neutral_active_drop = is_neutral_active_drop;
                entry.is_neutral_passive_drop = is_neutral_passive_drop;
                self.output(entry)?;
            }
        }
        Ok(())
    }

    #[on_combat_log]
    fn handle_cle(&mut self, ctx: &Context, cle: &CombatLogEntry) -> ObserverResult {
        let time = cle.timestamp()?.round();
        self.time = time as i32;
        let mut entry = Entry::new(time);
        entry.r#type = debug_name_to_screaming_snake(cle.r#type()).into();
        entry.attackername = cle.attacker_name().unwrap_or("dota_unknown").to_string().into();
        entry.targetname = cle.target_name().unwrap_or("dota_unknown").to_string().into();
        entry.sourcename = cle.damage_source_name().unwrap_or("dota_unknown").to_string().into();
        entry.targetsourcename = cle.target_source_name().unwrap_or("dota_unknown").to_string().into();
        entry.inflictor = cle.inflictor_name().unwrap_or("dota_unknown").to_string().into();
        entry.attackerhero = cle.is_attacker_hero().unwrap_or(false).into();
        entry.targethero = cle.is_target_hero().unwrap_or(false).into();
        entry.attackerillusion = cle.is_attacker_illusion().unwrap_or(false).into();
        entry.targetillusion = cle.is_target_illusion().unwrap_or(false).into();
        entry.value = (cle.value().unwrap_or_default() as i32).into();
        if cle.r#type() == DotaCombatlogTypes::DotaCombatlogDeath && entry.targethero == Some(true) {
            entry.tick = Some(ctx.tick());
            let players = &self.valid_indices[..self.counters.len()];
            entry.assist_slots = assist_slots(players, cle.assist_players());
        }
        entry.stun_duration = cle.stun_duration().ok().filter(|v| v.is_finite() && *v > 0.0);
        entry.slow_duration = cle.slow_duration().ok().filter(|v| v.is_finite() && *v > 0.0);

        if cle.r#type() == DotaCombatlogTypes::DotaCombatlogPurchase {
            entry.valuename = cle.value_name().ok().map(|x| x.into());
        }
        if cle.r#type() == DotaCombatlogTypes::DotaCombatlogGold {
            entry.gold_reason = cle.gold_reason().ok();
        }
        if cle.r#type() == DotaCombatlogTypes::DotaCombatlogXp {
            entry.xp_reason = cle.xp_reason().ok();
        }

        self.combat_log.annotate(&mut entry, &self.name_to_slot);

        if cle.r#type() == DotaCombatlogTypes::DotaCombatlogGameState && cle.value()? == 5 && self.start_time == 0.0 {
            self.start_time = time;
            self.flush_log_buffer()?;
        }

        if cle.r#type() == DotaCombatlogTypes::DotaCombatlogGameState && cle.value()? == 6 {
            self.post_game = true;
        }

        if (cle.r#type() as i32) <= (DotaCombatlogTypes::DotaCombatlogFirstBlood as i32) {
            self.output(entry)?;
        }

        Ok(())
    }

    #[on_message]
    fn on_chat_event(&mut self, ctx: &Context, event: CDotaUserMsgChatEvent) -> ObserverResult {
        let mut entry = Entry::new(self.time(ctx)?);
        entry.r#type = debug_name_to_screaming_snake(event.r#type()).into();
        entry.player1 = event.playerid_1().into();
        entry.player2 = event.playerid_2().into();
        entry.value = (event.value() as i32).into();
        self.output(entry)
    }

    #[on_message]
    fn on_all_chat_message(&mut self, ctx: &Context, event: CDotaUserMsgChatMessage) -> ObserverResult {
        let mut entry = Entry::new(self.time(ctx)?);
        entry.r#type = if event.channel_type() == 11 {
            "chat".to_string().into()
        } else {
            event.channel_type().to_string().into()
        };
        entry.slot = event.source_player_id().into();
        entry.key = event.message_text().to_string().into();
        self.output(entry)
    }

    #[on_message]
    fn on_legacy_chat(&mut self, ctx: &Context, message: CUserMessageSayText2) -> ObserverResult {
        let mut entry = Entry::new(self.time(ctx)?);
        entry.r#type = Some("chat".into());
        entry.unit = Some(message.param1().into());
        entry.key = Some(message.param2().into());
        entry.slot = ctx
            .entities()
            .get_by_index(message.entityindex() as usize)
            .ok()
            .and_then(|entity| self.get_player_slot(entity).ok());
        self.output(entry)
    }

    #[on_message]
    fn on_chat_wheel(&mut self, ctx: &Context, event: CDotaUserMsgChatWheel) -> ObserverResult {
        let mut entry = Entry::new(self.time(ctx)?);
        entry.r#type = "chatwheel".to_string().into();
        entry.slot = event.player_id().into();
        entry.key = event.chat_message_id().to_string().into();
        self.output(entry)
    }
}

impl GameTimeObserver for App {
    fn on_game_started(&mut self, _ctx: &Context, start_time: f32) -> ObserverResult {
        if self.start_time == 0.0 {
            self.start_time = start_time.round();
            self.flush_log_buffer()?;
        }
        Ok(())
    }
}

impl WardsObserver for App {
    fn on_ward(&mut self, ctx: &Context, ward_class: WardClass, event: WardEvent, ward: &Entity) -> ObserverResult {
        let mut entry = Entry::new(self.time(ctx)?);

        let is_obs = ward_class == WardClass::Observer;
        let (x, y, z, vec_x, vec_y, vec_z, owner_handle) = {
            let fields = self.wards.get(ward.class());
            (
                fields.cell_x(ward),
                fields.cell_y(ward),
                fields.cell_z(ward),
                fields.vec_x(ward),
                fields.vec_y(ward),
                fields.vec_z(ward),
                fields.owner_entity(ward),
            )
        };

        entry.r#type = (if is_obs { "obs".to_string() } else { "sen".to_string() } + if event != WardEvent::Placed { "_left" } else { "" }).into();
        entry.entityleft = (event != WardEvent::Placed).into();
        entry.ehandle = ward.handle().into();
        if let (Some(x), Some(y), Some(z)) = (x, y, z) {
            entry.x = Self::precise_location(x, vec_x);
            entry.y = Self::precise_location(y, vec_y);
            entry.z = Self::precise_location(z, vec_z);
        }

        let owner_handle: usize = owner_handle.context("m_hOwnerEntity")?;
        if let Ok(owner) = ctx.entities().get_by_handle(owner_handle) {
            entry.slot = self.get_player_slot(owner)?.into();
        }

        match event {
            WardEvent::Placed | WardEvent::Expired => self.output(entry),
            WardEvent::Killed(killer) => {
                entry.attackername = killer.to_string().into();
                self.output(entry)
            }
        }
    }
}

fn main() -> anyhow::Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    let Some(filepath) = args.get(1) else {
        eprintln!("Usage: {} <demofile>", args[0]);
        return Ok(());
    };

    let start = std::time::Instant::now();

    let input = BufReader::new(std::fs::File::open(filepath)?);
    let mut parser = Parser::from_reader(input)?;

    let game_time = parser.register_observer::<GameTime>();
    let wards = parser.register_observer::<Wards>();
    let app = parser.register_observer::<App>();

    app.borrow_mut().game_time = game_time.clone();
    app.borrow_mut().output = Some(BufWriter::new(std::io::stdout()));

    game_time.borrow_mut().register_observer(app.clone());
    wards.borrow_mut().register_observer(app.clone());

    parser.run_to_end()?;
    app.borrow_mut().flush_writer()?;
    eprintln!("Elapsed: {:?}", start.elapsed());

    Ok(())
}
