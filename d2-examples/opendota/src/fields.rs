use source2_demo::fields;

fields! {
    pub(super) OwnerFields {
        player_id: i32 = "m_nPlayerID",
        legacy_player_id: i32 = "m_iPlayerID",
        player_owner_id: i32 = "m_iPlayerOwnerID",
    }
}

fields! {
    pub(super) EquipmentFields {
        name_string_table_index: usize = "m_pEntity.m_nameStringTableIndex",
        name_stringable_index: usize = "m_pEntity.m_nameStringableIndex",
        current_charges: u32 = "m_iCurrentCharges",
        secondary_charges: u32 = "m_iSecondaryCharges",
        level: u32 = "m_iLevel",
    }
}

fields! {
    pub(super) DraftFields {
        stage: u32 = "m_pGameRules.m_nGameState",
        game_state: i32 = "m_pGameRules.m_nGameState",
        player_ids_in_control: u64 = "m_pGameRules.m_iPlayerIDsInControl",
        active_team: u32 = "m_pGameRules.m_iActiveTeam",
        ban[index]: i32 = "m_pGameRules.m_BannedHeroes.*",
        pick[index]: i32 = "m_pGameRules.m_SelectedHeroes.*",
        extra_time[index]: f32 = "m_pGameRules.m_fExtraTimeRemaining.*",
    }
}

fields! {
    pub(super) ClockFields {
        game_paused: bool = "m_pGameRules.m_bGamePaused",
        pause_start_tick: i32 = "m_pGameRules.m_nPauseStartTick",
        game_time: f32 = "m_pGameRules.m_fGameTime",
        total_paused_ticks: i32 = "m_pGameRules.m_nTotalPausedTicks",
        game_start_time: f32 = "m_pGameRules.m_flGameStartTime",
    }
}

fields! {
    pub(super) PlayerFields {
        player_team[index]: i32 = "m_vecPlayerData.*.m_iPlayerTeam",
        team_slot[index]: i32 = "m_vecPlayerTeamData.*.m_iTeamSlot",
        player_steam_id[index]: u64 = "m_vecPlayerData.*.m_iPlayerSteamID",
        selected_hero_id[index]: i32 = "m_vecPlayerTeamData.*.m_nSelectedHeroID",
        selected_hero[index]: usize = "m_vecPlayerTeamData.*.m_hSelectedHero",
        selected_hero_variant[index]: i32 = "m_vecPlayerTeamData.*.m_nSelectedHeroVariant",
        has_repicked[index]: bool = "m_vecPlayerTeamData.*.m_bHasRepicked",
        has_randomed[index]: bool = "m_vecPlayerTeamData.*.m_bHasRandomed",
        has_predicted_victory[index]: bool = "m_vecPlayerTeamData.*.m_bHasPredictedVictory",
        first_blood_claimed[index]: i32 = "m_vecPlayerTeamData.*.m_iFirstBloodClaimed",
        team_fight_participation[index]: f32 = "m_vecPlayerTeamData.*.m_flTeamFightParticipation",
        level[index]: u32 = "m_vecPlayerTeamData.*.m_iLevel",
        kills[index]: u32 = "m_vecPlayerTeamData.*.m_iKills",
        deaths[index]: u32 = "m_vecPlayerTeamData.*.m_iDeaths",
        assists[index]: u32 = "m_vecPlayerTeamData.*.m_iAssists",
        selected_hero_badge_xp[index]: i32 = "m_vecPlayerTeamData.*.m_unSelectedHeroBadgeXP",
    }
}

fields! {
    pub(super) TeamFields {
        deny_count[index]: u32 = "m_vecDataTeam.*.m_iDenyCount",
        observer_wards_placed[index]: u32 = "m_vecDataTeam.*.m_iObserverWardsPlaced",
        sentry_wards_placed[index]: u32 = "m_vecDataTeam.*.m_iSentryWardsPlaced",
        creeps_stacked[index]: u32 = "m_vecDataTeam.*.m_iCreepsStacked",
        camps_stacked[index]: u32 = "m_vecDataTeam.*.m_iCampsStacked",
        rune_pickups[index]: u32 = "m_vecDataTeam.*.m_iRunePickups",
        tower_kills[index]: u32 = "m_vecDataTeam.*.m_iTowerKills",
        roshan_kills[index]: u32 = "m_vecDataTeam.*.m_iRoshanKills",
        hero_damage[index]: f32 = "m_vecDataTeam.*.m_flHeroDamage",
        net_worth[index]: u32 = "m_vecDataTeam.*.m_iNetWorth",
        total_earned_gold[index]: u32 = "m_vecDataTeam.*.m_iTotalEarnedGold",
        last_hit_count[index]: u32 = "m_vecDataTeam.*.m_iLastHitCount",
        total_earned_xp[index]: u32 = "m_vecDataTeam.*.m_iTotalEarnedXP",
        stuns[index]: f32 = "m_vecDataTeam.*.m_fStuns",
        tower_damage[index]: f32 = "m_vecDataTeam.*.m_flTowerDamage",
    }
}

fields! {
    pub(super) PositionFields {
        cell_x: u8 = "CBodyComponent.m_cellX",
        cell_y: u8 = "CBodyComponent.m_cellY",
        vec_x: f32 = "CBodyComponent.m_vecX",
        vec_y: f32 = "CBodyComponent.m_vecY",
        hero_facet_key: u64 = "m_iHeroFacetKey",
        life_state: u32 = "m_lifeState",
    }
}

fields! {
    pub(super) DropFields {
        account_id: u64 = "m_iAccountID",
        item_definition_index: i32 = "m_iItemDefinitionIndex",
        is_neutral_active_drop: bool = "m_bIsNeutralActiveDrop",
        is_neutral_passive_drop: bool = "m_bIsNeutralPassiveDrop",
        neutral_drop_team: i32 = "m_nNeutralDropTeam",
    }
}

fields! {
    pub(super) WardFields {
        cell_x: u8 = "CBodyComponent.m_cellX",
        cell_y: u8 = "CBodyComponent.m_cellY",
        cell_z: u8 = "CBodyComponent.m_cellZ",
        vec_x: f32 = "CBodyComponent.m_vecX",
        vec_y: f32 = "CBodyComponent.m_vecY",
        vec_z: f32 = "CBodyComponent.m_vecZ",
        owner_entity: usize = "m_hOwnerEntity",
    }
}

fields! {
    pub(super) HeroFields {
        items[index]: usize = "m_hItems.*",
        abilities[index]: usize = "m_hAbilities.*",
        legacy_abilities[index]: usize = "m_vecAbilities.*",
    }
}
