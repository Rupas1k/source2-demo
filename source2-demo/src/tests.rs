//! Malformed filters must never silently subscribe to every event.
//!
//! ```compile_fail
//! use source2_demo::prelude::*;
//! struct Invalid;
//! #[observer]
//! impl Invalid {
//!     #[on_entity(name = "CTest")]
//!     fn handle(&mut self) -> ObserverResult { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail
//! use source2_demo::prelude::*;
//! struct Invalid;
//! #[observer]
//! impl Invalid {
//!     #[on_game_event(name = unknown("player_death"))]
//!     fn handle(&mut self) -> ObserverResult { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail
//! use source2_demo::prelude::*;
//! struct Invalid;
//! #[observer]
//! impl Invalid {
//!     #[on_string_table(name = "userinfo", name = "other")]
//!     fn handle(&mut self) -> ObserverResult { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail
//! use source2_demo::prelude::*;
//! struct Invalid;
//! #[observer]
//! impl Invalid {
//!     #[on_tick_end("ignored")]
//!     fn handle(&mut self) -> ObserverResult { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail
//! use source2_demo::prelude::*;
//! struct Invalid;
//! #[rewriter]
//! impl Invalid {
//!     #[rewrite_field(field = any())]
//!     fn replace(&mut self, value: bool) -> bool { !value }
//! }
//! ```

//!
//! ```compile_fail
//! use source2_demo::prelude::*;
//! fields! { Stats { hp: i32 = "hp" } }
//! struct Invalid;
//! #[observer]
//! #[track_fields(fields = Stats, field = "other")]
//! impl Invalid {}
//! ```

//!
//! ```compile_fail
//! use source2_demo::fields;
//! fields! { WrongCount { kills[player, slot]: u32 = "players.*.kills" } }
//! ```
//!
//! ```compile_fail
//! use source2_demo::fields;
//! fields! { PartialWildcard { kills[player]: u32 = "players.*x.kills" } }
//! ```

#![allow(clippy::field_reassign_with_default)]

#[cfg(all(feature = "dota", feature = "deadlock"))]
#[derive(Default)]
struct BothCombatObserver;

#[cfg(all(feature = "dota", feature = "deadlock"))]
#[observer]
impl BothCombatObserver {
    #[source2_demo_macros::on_combat_log]
    fn dota(&mut self, _entry: &CombatLogEntry) -> ObserverResult {
        Ok(())
    }

    #[source2_demo_macros::on_combat_log]
    fn citadel(&mut self, _entry: &CitadelCombatLogEntry) -> ObserverResult {
        Ok(())
    }
}

#[cfg(all(feature = "dota", feature = "deadlock"))]
#[test]
fn combat_log_macro_infers_both_game_interests() {
    let interests = BothCombatObserver.interests();
    assert!(interests.contains(
        Interests::COMBAT_LOG_ENTRIES
            | Interests::CITADEL_COMBAT_LOG_ENTRIES
            | Interests::STRING_TABLE_STATE
    ));
}

#[cfg(feature = "deadlock")]
#[derive(Default)]
struct CitadelCombatObserver {
    values: Vec<u32>,
}

#[cfg(feature = "deadlock")]
#[observer]
#[source2_demo_macros::uses_combat_log]
impl CitadelCombatObserver {
    #[source2_demo_macros::on_combat_log]
    fn entry(&mut self, entry: &CitadelCombatLogEntry) -> ObserverResult {
        assert_eq!(
            entry.r#type(),
            crate::proto::ECitadelCombatLogTypes::KECitadelCombatLogDamage
        );
        assert!(entry.attacker_name().is_err());
        self.values.push(entry.value()?);
        Ok(())
    }
}

#[cfg(feature = "deadlock")]
fn citadel_server_info() -> Vec<u8> {
    let mut server_info = CSvcMsgServerInfo::default();
    server_info.max_classes = Some(128);
    server_info.game_dir = Some("/opt/srcds/deadlock/citadel_v7777/citadel".to_string());
    server_info.encode_to_vec()
}

#[cfg(feature = "deadlock")]
#[test]
fn citadel_combat_log_waits_for_name_table() {
    let entry = crate::proto::CMsgCitadelCombatLogEntry {
        r#type: Some(crate::proto::ECitadelCombatLogTypes::KECitadelCombatLogDamage as i32),
        value: Some(123),
        ..Default::default()
    };

    let payload = entry.encode_to_vec();
    let server_info = citadel_server_info();
    let replay = replay_with_playback_ticks(
        20,
        &[
            (
                EDemoCommands::DemPacket,
                1,
                demo_packet_payload(&[
                    (SvcMessages::SvcServerInfo as i32, &server_info),
                    (
                        CitadelUserMessageIds::KEUserMsgCombatLogEntry as i32,
                        &payload,
                    ),
                ]),
            ),
            (EDemoCommands::DemSyncTick, 2, sync_payload()),
            (EDemoCommands::DemSyncTick, 3, sync_payload()),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<CitadelCombatObserver>();

    parser.run_to_end().unwrap();
    assert!(observer.borrow().values.is_empty());
    assert_eq!(parser.citadel_combat_log.len(), 1);
}

#[cfg(feature = "deadlock")]
#[test]
fn citadel_combat_log_dispatches_at_tick_end_with_names() {
    let entry = crate::proto::CMsgCitadelCombatLogEntry {
        r#type: Some(crate::proto::ECitadelCombatLogTypes::KECitadelCombatLogDamage as i32),
        value: Some(123),
        ..Default::default()
    };
    let payload = entry.encode_to_vec();
    let server_info = citadel_server_info();
    let replay = replay_with_playback_ticks(
        20,
        &[
            (
                EDemoCommands::DemPacket,
                1,
                demo_packet_payload(&[
                    (SvcMessages::SvcServerInfo as i32, &server_info),
                    (
                        CitadelUserMessageIds::KEUserMsgCombatLogEntry as i32,
                        &payload,
                    ),
                ]),
            ),
            (EDemoCommands::DemSyncTick, 2, sync_payload()),
            (EDemoCommands::DemSyncTick, 3, sync_payload()),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.context.string_tables.tables.push(StringTable {
        name: "CombatLogNames".into(),
        ..Default::default()
    });
    parser
        .context
        .string_tables
        .name_to_table
        .insert("CombatLogNames".into(), 0);
    let observer = parser.register_observer::<CitadelCombatObserver>();

    parser.run_to_end().unwrap();
    assert_eq!(observer.borrow().values, vec![123]);
    assert!(parser.citadel_combat_log.is_empty());
}

#[cfg(any(feature = "dota", feature = "deadlock"))]
mod skipped_combat_logs {
    use super::*;

    fn install_combat_log_names<R: MessageReader>(parser: &mut Parser<R>) {
        parser.context.string_tables.tables.push(StringTable {
            name: "CombatLogNames".into(),
            ..Default::default()
        });
        parser
            .context
            .string_tables
            .name_to_table
            .insert("CombatLogNames".into(), 0);
    }

    #[cfg(feature = "dota")]
    #[derive(Default)]
    struct DotaCombatObserver {
        values: Vec<u32>,
    }

    #[cfg(feature = "dota")]
    #[observer]
    #[source2_demo_macros::uses_combat_log]
    impl DotaCombatObserver {
        #[source2_demo_macros::on_combat_log]
        fn entry(&mut self, entry: &CombatLogEntry) -> ObserverResult {
            self.values.push(entry.value()?);
            Ok(())
        }
    }

    #[cfg(feature = "dota")]
    fn dota_server_info() -> Vec<u8> {
        let mut server_info = CSvcMsgServerInfo::default();
        server_info.max_classes = Some(128);
        server_info.game_dir = Some("/opt/srcds/dota/dota_v7777/dota".to_string());
        server_info.encode_to_vec()
    }

    #[cfg(feature = "dota")]
    #[test]
    fn jump_to_tick_drops_dota_combat_logs_from_skipped_ticks() {
        let early = crate::proto::CMsgDotaCombatLogEntry {
            value: Some(11),
            ..Default::default()
        }
        .encode_to_vec();
        let later = crate::proto::CMsgDotaCombatLogEntry {
            value: Some(101),
            ..Default::default()
        }
        .encode_to_vec();
        let server_info = dota_server_info();
        let combat = |payload: &[u8]| {
            demo_packet_payload(&[(EDotaUserMessages::DotaUmCombatLogDataHltv as i32, payload)])
        };
        let replay = replay_with_playback_ticks(
            20,
            &[
                (
                    EDemoCommands::DemPacket,
                    0,
                    demo_packet_payload(&[(SvcMessages::SvcServerInfo as i32, &server_info)]),
                ),
                (EDemoCommands::DemSyncTick, 0, sync_payload()),
                (EDemoCommands::DemPacket, 1, combat(&early)),
                (EDemoCommands::DemPacket, 10, combat(&later)),
            ],
        );

        let mut jumped = Parser::from_slice(&replay).unwrap();
        jumped.combat_log.push_back(Default::default());
        let observer = jumped.register_observer::<DotaCombatObserver>();
        // A jump from the start resets string tables. Names are installed again
        // after the jump, which is when a skipped entry would otherwise be delivered.
        jumped.jump_to_tick(5).unwrap();
        assert!(observer.borrow().values.is_empty());
        assert!(jumped.combat_log.is_empty());
        install_combat_log_names(&mut jumped);
        jumped.run_to_tick(10).unwrap();
        assert_eq!(observer.borrow().values, vec![101]);

        let mut linear = Parser::from_slice(&replay).unwrap();
        install_combat_log_names(&mut linear);
        let observer = linear.register_observer::<DotaCombatObserver>();
        linear.run_to_tick(10).unwrap();
        assert_eq!(observer.borrow().values, vec![11, 101]);
    }

    #[cfg(feature = "deadlock")]
    #[test]
    fn jump_to_tick_drops_citadel_combat_logs_from_skipped_ticks() {
        let early = crate::proto::CMsgCitadelCombatLogEntry {
            r#type: Some(crate::proto::ECitadelCombatLogTypes::KECitadelCombatLogDamage as i32),
            value: Some(11),
            ..Default::default()
        }
        .encode_to_vec();
        let later = crate::proto::CMsgCitadelCombatLogEntry {
            r#type: Some(crate::proto::ECitadelCombatLogTypes::KECitadelCombatLogDamage as i32),
            value: Some(101),
            ..Default::default()
        }
        .encode_to_vec();
        let server_info = citadel_server_info();
        let combat = |payload: &[u8]| {
            demo_packet_payload(&[(
                CitadelUserMessageIds::KEUserMsgCombatLogEntry as i32,
                payload,
            )])
        };
        let replay = replay_with_playback_ticks(
            20,
            &[
                (
                    EDemoCommands::DemPacket,
                    0,
                    demo_packet_payload(&[(SvcMessages::SvcServerInfo as i32, &server_info)]),
                ),
                (EDemoCommands::DemSyncTick, 0, sync_payload()),
                (EDemoCommands::DemPacket, 1, combat(&early)),
                (EDemoCommands::DemPacket, 10, combat(&later)),
            ],
        );

        let mut jumped = Parser::from_slice(&replay).unwrap();
        jumped.citadel_combat_log.push_back(Default::default());
        let observer = jumped.register_observer::<CitadelCombatObserver>();
        // A jump from the start resets string tables. Names are installed again
        // after the jump, which is when a skipped entry would otherwise be delivered.
        jumped.jump_to_tick(5).unwrap();
        assert!(observer.borrow().values.is_empty());
        assert!(jumped.citadel_combat_log.is_empty());
        install_combat_log_names(&mut jumped);
        jumped.run_to_tick(10).unwrap();
        assert_eq!(observer.borrow().values, vec![101]);

        let mut linear = Parser::from_slice(&replay).unwrap();
        install_combat_log_names(&mut linear);
        let observer = linear.register_observer::<CitadelCombatObserver>();
        linear.run_to_tick(10).unwrap();
        assert_eq!(observer.borrow().values, vec![11, 101]);
    }
}

#[cfg(feature = "deadlock")]
use crate::CitadelCombatLogEntry;

use crate::error::ParserError;
use crate::parser::{Context, DemoRunner, Interests, Observer, ObserverResult, Parser};
#[cfg(feature = "deadlock")]
use crate::proto::CitadelUserMessageIds;
use crate::proto::{
    csvc_msg_game_event, csvc_msg_game_event_list, CDemoFileInfo, CDemoPacket, CNetMsgTick,
    CSvcMsgCreateStringTable, CSvcMsgGameEvent, CSvcMsgGameEventList, CSvcMsgServerInfo,
    CSvcMsgUpdateStringTable, CUserMessageSayText2, EBaseGameEvents, EBaseUserMessages,
    EDemoCommands, Message, NetMessages, SvcMessages,
};
#[cfg(feature = "dota")]
use crate::proto::{CDotaUserMsgChatMessage, EDotaUserMessages};
use crate::stream::reader::{BitsReader, MessageReader, SliceReader};
use crate::writer::{
    write_demo_message, write_demo_message_with_compression, write_var_u64_to_vec, BitsWriter,
    BitstreamWriter,
};
use crate::writer::{DemoRewriter, DemoWriter, MessageRewrite, PacketMessage, RewriteInterests};
#[cfg(feature = "dota")]
use crate::CombatLogEntry;
use crate::{Entity, FieldValue, GameEvent, StringTable};
use bitter::{BitReader, LittleEndianReader};
use source2_demo_macros::{
    observer, on_entity, on_game_event, on_message, rewrite_demo_message, rewrite_field,
    rewrite_packet_message, rewriter, wants_full_packet_snapshot,
};
use std::io::Cursor;

fn read_var_u64_from_bytes(bytes: &[u8]) -> u64 {
    let mut reader = LittleEndianReader::new(bytes);
    let mut value = 0_u64;
    let mut shift = 0;
    loop {
        let byte = reader.read_u8().expect("varint byte");
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return value;
        }
        shift += 7;
    }
}

fn read_var_u32_from_bytes(bytes: &[u8]) -> u32 {
    read_var_u64_from_bytes(bytes) as u32
}

fn decode_zigzag_i32(value: u32) -> i32 {
    ((value >> 1) as i32) ^ (-((value & 1) as i32))
}

fn minimal_replay() -> Vec<u8> {
    replay_with_messages(&[(
        EDemoCommands::DemFileInfo,
        0,
        CDemoFileInfo::default().encode_to_vec(),
    )])
}

fn replay_with_messages(messages: &[(EDemoCommands, u32, Vec<u8>)]) -> Vec<u8> {
    let mut replay = Vec::new();
    replay.extend_from_slice(b"PBDEMS2\0");
    replay.extend_from_slice(&16_u32.to_le_bytes());
    replay.extend_from_slice(&[0; 4]);
    for (msg_type, tick, payload) in messages {
        write_demo_message(&mut replay, *msg_type, *tick, payload).unwrap();
    }
    replay
}

fn replay_with_playback_ticks(
    playback_ticks: i32,
    messages: &[(EDemoCommands, u32, Vec<u8>)],
) -> Vec<u8> {
    let mut file_info = CDemoFileInfo::default();
    file_info.playback_ticks = Some(playback_ticks);
    let mut all_messages = vec![(EDemoCommands::DemFileInfo, 0, file_info.encode_to_vec())];
    all_messages.extend_from_slice(messages);
    replay_with_messages(&all_messages)
}

fn sync_payload() -> Vec<u8> {
    Vec::new()
}

impl<R: MessageReader, W: std::io::Write + std::io::Seek> DemoWriter<'_, R, W> {
    fn rewrite_packet_data(
        &mut self,
        tick: u32,
        data: &[u8],
        process_state: bool,
    ) -> Result<Vec<u8>, ParserError> {
        use crate::rewrite::packet::PacketDataRewrite;

        match self.rewrite_packet_data_if_changed(tick, data, process_state)? {
            PacketDataRewrite::Unchanged => Ok(data.to_vec()),
            PacketDataRewrite::Changed(data) => Ok(data),
        }
    }
}

fn demo_packet_payload(messages: &[(i32, &[u8])]) -> Vec<u8> {
    CDemoPacket {
        data: Some(packet_data(messages)),
    }
    .encode_to_vec()
}

fn packet_data(messages: &[(i32, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer = BitstreamWriter::new(&mut out);
    for (msg_type, payload) in messages {
        writer.write_ubit_var(*msg_type as u32).unwrap();
        writer.write_var_u32(payload.len() as u32).unwrap();
        writer.write_bytes(payload).unwrap();
    }
    writer.flush().unwrap();
    drop(writer);
    out
}

fn decode_packet_data(data: &[u8]) -> Vec<(i32, Vec<u8>)> {
    let mut reader = SliceReader::new(data);
    let mut messages = Vec::new();
    while reader.remaining_bytes() != 0 {
        let msg_type = reader.read_ubit_var() as i32;
        let size = reader.read_var_u32();
        messages.push((msg_type, reader.read_bytes(size)));
    }
    messages
}

fn demo_message_types(replay: &[u8]) -> Vec<EDemoCommands> {
    let mut reader = SliceReader::new(replay);
    reader.seek(16);
    let mut messages = Vec::new();
    while let Some(message) = reader.read_next_message().unwrap() {
        messages.push(message.msg_type);
    }
    messages
}

#[test]
fn parser_rejects_wrong_magic_and_truncated_headers() {
    assert!(matches!(
        Parser::from_slice(b""),
        Err(ParserError::WrongMagic)
    ));
    assert!(matches!(
        Parser::from_slice(b"NOTDEMO!12345678"),
        Err(ParserError::WrongMagic)
    ));
}

#[test]
fn parser_reads_file_info_from_slice_header_offset() {
    let replay = replay_with_playback_ticks(321, &[]);
    let parser = Parser::from_slice(&replay).unwrap();

    assert_eq!(parser.replay_info().playback_ticks(), 321);
    assert_eq!(parser.context().tick(), u32::MAX);
}

#[test]
fn parser_from_reader_reads_same_file_info() {
    let replay = replay_with_playback_ticks(654, &[]);
    let parser = Parser::from_reader(Cursor::new(replay)).unwrap();

    assert_eq!(parser.replay_info().playback_ticks(), 654);
}

#[test]
fn ubit_var_round_trips_bucket_boundaries() {
    for value in [0, 1, 15, 16, 255, 256, 4095, 4096, u32::MAX] {
        let mut out = Vec::new();
        let mut writer = BitstreamWriter::new(&mut out);
        writer.write_ubit_var(value).expect("write ubit_var");
        writer.flush().expect("flush");
        drop(writer);

        let mut reader = SliceReader::new(&out);
        assert_eq!(reader.read_ubit_var(), value);
    }
}

#[test]
fn var_u32_round_trips_boundaries() {
    for value in [0, 1, 127, 128, 16_384, u32::MAX] {
        let mut out = Vec::new();
        let mut writer = BitstreamWriter::new(&mut out);
        writer.write_var_u32(value).expect("write var_u32");
        writer.flush().expect("flush");
        drop(writer);

        let mut reader = SliceReader::new(&out);
        assert_eq!(reader.read_var_u32(), value);
    }
}

#[test]
fn var_i32_round_trips_zigzag_edges() {
    for value in [
        0,
        1,
        -1,
        2,
        -2,
        (1 << 30) - 1,
        1 << 30,
        -(1 << 30),
        -(1 << 30) - 1,
        i32::MAX,
        i32::MIN,
    ] {
        let mut out = Vec::new();
        let mut writer = BitstreamWriter::new(&mut out);
        writer.write_var_i32(value).expect("write var_i32");
        writer.flush().expect("flush");
        drop(writer);

        assert_eq!(decode_zigzag_i32(read_var_u32_from_bytes(&out)), value);
        assert_eq!(SliceReader::new(&out).read_var_i32(), value);
    }
}

#[test]
fn byte_var_u64_round_trips_boundaries() {
    for value in [0, 1, 127, 128, 16_384, u32::MAX as u64, u64::MAX] {
        let bytes = write_var_u64_to_vec(value);
        assert_eq!(read_var_u64_from_bytes(&bytes), value);
    }
}

#[test]
fn normal_sign_bit_matches_reader_encoding() {
    for (value, expected_sign_bit) in [(1.0, false), (-1.0, true)] {
        let mut out = Vec::new();
        let mut writer = BitstreamWriter::new(&mut out);
        writer.write_normal(value).expect("write normal");
        writer.flush().expect("flush");
        drop(writer);

        let mut reader = LittleEndianReader::new(&out);
        assert_eq!(reader.read_bit(), Some(expected_sign_bit));
    }
}

#[test]
fn field_type_display_preserves_generic_pointer_and_array_syntax() {
    use crate::entity::field::FieldType;

    let ty = FieldType::new("CUtlVector<CHandle<CUnit>>[4]");
    assert_eq!(ty.to_string(), "CUtlVector< CHandle< CUnit > >[4]");
    assert_eq!(
        FieldType::new("CBodyComponent").to_string(),
        "CBodyComponent*"
    );
}

#[test]
fn quantized_scalar_and_vector_reuse_component_settings() {
    use crate::entity::field::{Decode, Encode, FieldDecoder, FieldProperties, FieldType, Skip};

    let properties = FieldProperties {
        encoder: None,
        encoder_flags: 0,
        bit_count: 8,
        low_value: 0.0,
        high_value: 255.0,
    };
    let scalar = FieldDecoder::from_field(&FieldType::new("float32"), properties);
    let vector = FieldDecoder::from_field(&FieldType::new("Vector"), properties);
    let value = FieldValue::Vector3D([0.0, 32.0, 128.0]);
    let mut bytes = Vec::new();
    let mut writer = BitstreamWriter::new(&mut bytes);
    vector.encode(&mut writer, &value).unwrap();
    scalar
        .encode(&mut writer, &FieldValue::Float(64.0))
        .unwrap();
    writer.flush().unwrap();
    drop(writer);
    assert_eq!(bytes, [0, 32, 128, 64]);

    let mut reader = SliceReader::new(&bytes);
    assert_eq!(vector.decode(&mut reader), value);
    scalar.skip(&mut reader);
    assert_eq!(reader.remaining_bytes(), 0);

    let mut reader = SliceReader::new(&bytes);
    vector.skip(&mut reader);
    assert_eq!(scalar.decode(&mut reader), FieldValue::Float(64.0));
}

#[test]
fn normal_vectors_and_simulation_time_ignore_component_bit_count() {
    use crate::entity::field::{
        Decode, Encode, FieldDecoder, FieldEncoder, FieldProperties, FieldType, Skip,
    };

    let special = |name, encoder| {
        FieldDecoder::from_field(
            &FieldType::new(name),
            FieldProperties {
                encoder: Some(encoder),
                encoder_flags: 0,
                bit_count: 0,
                low_value: 0.0,
                high_value: 0.0,
            },
        )
    };
    let normal = special("Vector", FieldEncoder::Normal);
    let time = special("GameTime_t", FieldEncoder::SimTime);
    let value = FieldValue::Vector3D([0.0, 0.0, -1.0]);
    let mut bytes = Vec::new();
    let mut writer = BitstreamWriter::new(&mut bytes);
    normal.encode(&mut writer, &value).unwrap();
    time.encode(&mut writer, &FieldValue::Float(2.0)).unwrap();
    writer.flush().unwrap();
    drop(writer);

    let mut reader = SliceReader::new(&bytes);
    assert_eq!(normal.decode(&mut reader), value);
    assert_eq!(reader.read_var_u32(), 60);
    let mut reader = SliceReader::new(&bytes);
    normal.skip(&mut reader);
    assert_eq!(time.decode(&mut reader), FieldValue::Float(2.0));
}

// CS2 CBeam m_fWidth. Truncating kept a RoundUp marker bit the server never wrote.
#[test]
fn round_up_dropped_when_high_quantizes_exactly() {
    use crate::entity::field::{Decode, FieldProperties, QuantizedFloatDecoder};

    let decoder = QuantizedFloatDecoder::new(&FieldProperties {
        encoder: None,
        encoder_flags: 1 << 1, // RoundUp
        bit_count: 10,
        low_value: 0.0,
        high_value: 102.3,
    });

    let mut bytes = Vec::new();
    let mut writer = BitstreamWriter::new(&mut bytes);
    writer.write_bits(10, 1023).unwrap();
    writer.write_bits(6, 0b101010).unwrap();
    writer.flush().unwrap();
    drop(writer);

    let mut reader = SliceReader::new(&bytes);
    assert_eq!(decoder.decode(&mut reader), FieldValue::Float(102.3));
    assert_eq!(reader.read_bits(6), 0b101010);
}

#[test]
fn indexes_unknown_and_compressed_commands_without_decoding() {
    use crate::reader::commands;
    use std::borrow::Cow;

    let mut file = b"PBDEMS2\0\0\0\0\0\0\0\0\0".to_vec();
    file.extend([31, 4, 1, 42, 65, 5, 1, 255]);
    let records = commands(&file).unwrap();
    assert_eq!((records[0].id, records[0].tick), (31, 4));
    assert!(matches!(records[0].payload(&file), Ok(Cow::Borrowed([42]))));
    assert!(records[1].compressed);
    assert_eq!(records[1].range, 23..24);
    assert!(records[1].payload(&file).is_err());
    assert!(commands(&file[..23]).is_err());

    let mut input = Cursor::new(&file);
    let indexed = crate::reader::commands_from_reader(&mut input).unwrap();
    assert_eq!(indexed.len(), records.len());
    for (actual, expected) in indexed.iter().zip(&records) {
        assert_eq!(actual.range, expected.range);
        assert_eq!(actual.id, expected.id);
        assert_eq!(actual.tick, expected.tick);
        assert_eq!(actual.compressed, expected.compressed);
    }
    assert!(indexed[1].read_payload(&mut input).is_err());
    assert_eq!(indexed[0].read_payload(&mut input).unwrap(), [42]);
    assert!(crate::reader::commands_from_reader(Cursor::new(&file[..23])).is_err());
}

mod full_packet_index {
    use super::*;

    #[test]
    fn full_packet_index_skips_payloads_and_restores_reader_position() {
        fn check(mut reader: impl crate::stream::reader::MessageReader, offsets: &[usize]) {
            reader.seek_command(16).unwrap();
            let mut index = crate::stream::reader::FullPacketIndex::default();
            for (target, expected) in [(2, 0..0), (3, 0..1), (3842, 0..1), (6000, 0..2), (3, 0..1)]
            {
                assert_eq!(index.before(&mut reader, target).unwrap(), expected);
                assert_eq!(reader.command_position(), 16);
            }
            assert_eq!(index.offset(0), offsets[0]);
            assert_eq!(index.offset(1), offsets[1]);
            reader.seek_command(offsets[1]).unwrap();
            assert_eq!(index.before(&mut reader, 4000).unwrap(), 1..2);
            assert_eq!(reader.command_position(), offsets[1]);
            assert_eq!(
                reader.next_header().unwrap().unwrap().id,
                EDemoCommands::DemFullPacket as u32
            );
        }

        let mut offsets = Vec::new();
        let mut file = vec![0; 16];
        for (kind, tick, size, compressed) in [
            (EDemoCommands::DemPacket, 0, 70000, false),
            (EDemoCommands::DemFullPacket, 2, 1024, true),
            (EDemoCommands::DemFullPacket, 3842, 1, false),
            (EDemoCommands::DemStop, 4000, 0, false),
            (EDemoCommands::DemFullPacket, 5000, 1, false),
        ] {
            if kind == EDemoCommands::DemFullPacket {
                offsets.push(file.len());
            }
            write_demo_message_with_compression(&mut file, kind, tick, &vec![7; size], compressed)
                .unwrap();
        }
        check(SliceReader::new(&file), &offsets);
        check(
            crate::reader::SeekableReader::new(Cursor::new(file)).unwrap(),
            &offsets,
        );

        let mut truncated = vec![0; 16];
        write_demo_message(&mut truncated, EDemoCommands::DemFullPacket, 2, &[7]).unwrap();
        let first_offset = 16;
        let resume = truncated.len();
        truncated.extend(write_var_u64_to_vec(EDemoCommands::DemFullPacket as u64));
        truncated.extend(write_var_u64_to_vec(10));
        truncated.extend(write_var_u64_to_vec(50));

        let mut reader = SliceReader::new(&truncated);
        reader.seek_command(16).unwrap();
        let mut index = crate::stream::reader::FullPacketIndex::default();
        assert_eq!(index.before(&mut reader, 2).unwrap(), 0..0);
        assert_eq!(index.offset(0), first_offset);
        assert_eq!(reader.command_position(), 16);
        assert!(index.before(&mut reader, 100).is_err());
        assert_eq!(reader.command_position(), 16);
        assert_eq!(index.offset(0), first_offset);

        let mut complete = truncated;
        complete.resize(complete.len() + 50, 0);
        let mut reader = SliceReader::new(&complete);
        reader.seek_command(16).unwrap();
        assert_eq!(index.before(&mut reader, 100).unwrap(), 0..2);
        assert_eq!(reader.command_position(), 16);
        assert_eq!(index.offset(0), first_offset);
        assert_eq!(index.offset(1), resume);
    }
}

#[test]
fn seekable_index_skips_large_payloads_and_reads_compressed_commands_out_of_order() {
    let mut file = b"PBDEMS2\0\0\0\0\0\0\0\0\0".to_vec();
    let large = vec![7; 70000];
    write_demo_message_with_compression(
        &mut file,
        EDemoCommands::DemPacket,
        u32::MAX,
        &large,
        false,
    )
    .unwrap();
    write_demo_message_with_compression(&mut file, EDemoCommands::DemPacket, 300, &[9; 1024], true)
        .unwrap();
    let mut input = Cursor::new(file);
    input.set_position(10);
    let commands = crate::reader::commands_from_reader(&mut input).unwrap();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].tick, -1);
    assert_eq!(commands[1].tick, 300);
    assert!(commands[1].compressed);
    assert_eq!(commands[1].read_payload(&mut input).unwrap(), [9; 1024]);
    assert_eq!(commands[0].read_payload(&mut input).unwrap(), large);
}

#[test]
fn rejects_short_payloads() {
    use crate::reader::packet_messages;

    let mut bytes = Vec::new();
    let mut writer = BitstreamWriter::new(&mut bytes);
    writer.write_ubit_var(0).unwrap();
    writer.write_bytes(&[2]).unwrap();
    writer.flush().unwrap();
    drop(writer);

    let mut messages = packet_messages(&bytes);
    assert!(matches!(
        messages.next(),
        Some(Err(ParserError::InvalidFrame("truncated packet message")))
    ));
    assert!(messages.next().is_none());
}

#[cfg(feature = "reflection")]
#[test]
fn namespaces_and_game_directories_select_the_field_schema() {
    use crate::metadata::{MessageFamily, MessageSchema};

    let schema = MessageSchema::new("/game/dota/").unwrap();
    let command = schema.descriptor(MessageFamily::Command, 4).unwrap();
    let packet = schema.descriptor(MessageFamily::Packet, 4).unwrap();
    assert_eq!(command.name(), "CDemoSendTables");
    assert!(packet.get_field_by_name("tick").is_some());
    assert_eq!(
        schema
            .descriptor(MessageFamily::Packet, 554)
            .unwrap()
            .name(),
        "CMsgDOTACombatLogEntry"
    );
    assert!(schema.descriptor(MessageFamily::Packet, u32::MAX).is_none());
}

#[test]
fn demo_message_writer_emits_header_and_payload() {
    let payload = [0xAA, 0xBB, 0xCC];
    let mut out = Vec::new();

    let written = write_demo_message(&mut out, EDemoCommands::DemPacket, 123, &payload)
        .expect("write demo message");

    assert_eq!(written, out.len());

    let mut reader = SliceReader::new(&out);
    assert_eq!(reader.read_var_u32(), EDemoCommands::DemPacket as u32);
    assert_eq!(reader.read_var_u32(), 123);
    assert_eq!(reader.read_var_u32(), payload.len() as u32);
    assert_eq!(reader.read_bytes(payload.len() as u32), payload);
}

#[test]
fn compressed_demo_message_round_trips_through_reader() {
    let payload = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let mut out = Vec::new();

    let written =
        write_demo_message_with_compression(&mut out, EDemoCommands::DemPacket, 123, payload, true)
            .expect("write compressed demo message");

    assert_eq!(written, out.len());

    let mut reader = SliceReader::new(&out);
    let message = reader
        .read_next_message()
        .expect("read message")
        .expect("message");
    assert_eq!(message.msg_type, EDemoCommands::DemPacket);
    assert_eq!(message.tick, 123);
    assert_eq!(message.buf, payload);
    assert!(message.compressed);
}

#[test]
fn string_table_updates_seed_key_history_once_and_reuse_it() {
    use crate::proto::CSvcMsgUpdateStringTable;
    use crate::writer::StringTableEntryUpdate;

    #[derive(Default)]
    struct Keys(Vec<String>);
    impl DemoRewriter for Keys {
        fn interests(&self) -> RewriteInterests {
            RewriteInterests::STRING_TABLE_ENTRIES
        }

        fn rewrite_string_table_entry(
            &mut self,
            _: &Context,
            _: u32,
            _: &str,
            entry: &mut StringTableEntryUpdate,
        ) -> Result<(), ParserError> {
            self.0.push(entry.key().unwrap().to_owned());
            Ok(())
        }
    }

    let replay = minimal_replay();
    let mut writer = DemoWriter::from_slice(&replay, Cursor::new(Vec::new())).unwrap();
    let keys = writer.register_rewriter::<Keys>();
    let table = StringTable::default();
    table.keys.borrow_mut().push("a".into());
    writer.parser.context.string_tables.tables.push(table);

    for (prefix_len, suffix) in [(1, b'b'), (2, b'c')] {
        let mut data = Vec::new();
        let mut bits = BitstreamWriter::new(&mut data);
        bits.write_bits(3, 0b111).unwrap(); // Next row, key present, compressed prefix.
        bits.write_bits(5, 0).unwrap(); // First history slot.
        bits.write_bits(5, prefix_len).unwrap();
        bits.write_bytes(&[suffix, 0]).unwrap();
        bits.write_bits(1, 0).unwrap(); // No value.
        bits.flush().unwrap();
        drop(bits);
        let mut msg = CSvcMsgUpdateStringTable {
            table_id: Some(0),
            num_changed_entries: Some(1),
            string_data: Some(data),
        };
        assert!(!writer
            .rewrite_update_string_table_entries(0, &mut msg)
            .unwrap());
    }
    assert_eq!(keys.borrow().0, ["ab", "abc"]);
}

#[test]
fn demo_writer_without_rewriters_preserves_demo_bytes() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&[(9999, &[1, 2, 3])]),
            ),
            (EDemoCommands::DemStop, 10, Vec::new()),
        ],
    );
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);

    writer.run().unwrap();
    let (_, output) = writer.into_parts();

    assert_eq!(output.into_inner(), replay);
}

#[test]
fn demo_writer_updates_parser_context_tick() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
            (EDemoCommands::DemStop, 10, Vec::new()),
        ],
    );
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);

    writer.run().unwrap();
    let (parser, _) = writer.into_parts();

    assert_eq!(parser.context().tick(), 10);
}

struct DropOuterDemoPacket;

impl DemoRewriter for DropOuterDemoPacket {
    fn interests(&self) -> RewriteInterests {
        RewriteInterests::DEMO_MESSAGE
    }

    fn rewrite_demo_message(
        &mut self,
        _ctx: &Context,
        _tick: u32,
        msg_type: EDemoCommands,
        _payload: &[u8],
    ) -> Result<MessageRewrite, ParserError> {
        if msg_type == EDemoCommands::DemPacket {
            Ok(MessageRewrite::Drop)
        } else {
            Ok(MessageRewrite::Keep)
        }
    }
}

#[test]
fn demo_writer_demo_message_rewriter_can_drop_outer_messages() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&[(9999, &[1, 2, 3])]),
            ),
            (EDemoCommands::DemStop, 10, Vec::new()),
        ],
    );
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);
    writer.add_rewriter(DropOuterDemoPacket);

    writer.run().unwrap();
    let (_, output) = writer.into_parts();

    assert_eq!(
        demo_message_types(&output.into_inner()),
        vec![
            EDemoCommands::DemFileInfo,
            EDemoCommands::DemSyncTick,
            EDemoCommands::DemStop,
        ]
    );
}

struct DropDemoSyncTick;

impl DemoRewriter for DropDemoSyncTick {
    fn interests(&self) -> RewriteInterests {
        RewriteInterests::DEMO_MESSAGE
    }

    fn rewrite_demo_message(
        &mut self,
        _ctx: &Context,
        _tick: u32,
        msg_type: EDemoCommands,
        _payload: &[u8],
    ) -> Result<MessageRewrite, ParserError> {
        if msg_type == EDemoCommands::DemSyncTick {
            Ok(MessageRewrite::Drop)
        } else {
            Ok(MessageRewrite::Keep)
        }
    }
}

#[test]
fn demo_writer_updates_spawn_groups_header_offset() {
    let replay = replay_with_messages(&[
        (
            EDemoCommands::DemFileInfo,
            0,
            CDemoFileInfo::default().encode_to_vec(),
        ),
        (EDemoCommands::DemSyncTick, 1, sync_payload()),
        (EDemoCommands::DemSpawnGroups, 2, Vec::new()),
    ]);
    let mut replay = replay;
    replay[12..16].copy_from_slice(&23_062_185_u32.to_le_bytes());
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);
    writer.add_rewriter(DropDemoSyncTick);

    writer.run().unwrap();
    let (_, output) = writer.into_parts();
    let output = output.into_inner();

    let mut file_info_command = Vec::new();
    write_demo_message(
        &mut file_info_command,
        EDemoCommands::DemFileInfo,
        0,
        &CDemoFileInfo::default().encode_to_vec(),
    )
    .unwrap();
    let expected_offset = (16 + file_info_command.len()) as u32;
    assert_eq!(
        u32::from_le_bytes(output[12..16].try_into().unwrap()),
        expected_offset
    );
    assert_ne!(expected_offset, 23_062_185);
}

#[test]
fn demo_writer_clears_spawn_groups_header_offset_when_absent() {
    let mut replay = minimal_replay();
    replay[12..16].copy_from_slice(&23_062_185_u32.to_le_bytes());
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);

    writer.run().unwrap();
    let (_, output) = writer.into_parts();

    assert_eq!(&output.into_inner()[12..16], &[0; 4]);
}

#[derive(Default)]
struct TypedDemoMessageRewriter {
    file_info_seen: bool,
}

#[rewriter]
impl TypedDemoMessageRewriter {
    #[rewrite_demo_message]
    fn rewrite_file_info(
        &mut self,
        _msg: &mut CDemoFileInfo,
    ) -> Result<MessageRewrite, ParserError> {
        self.file_info_seen = true;
        Ok(MessageRewrite::Keep)
    }
}

#[test]
fn demo_writer_demo_message_rewriter_supports_typed_handlers() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemStop, 10, Vec::new()),
        ],
    );
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);
    let rc = writer.register_rewriter::<TypedDemoMessageRewriter>();

    writer.run().unwrap();

    assert!(rc.borrow().file_info_seen);
}

#[derive(Default)]
struct DemoLifecycleObserver {
    demo_commands: Vec<(EDemoCommands, u32, usize)>,
    tick_starts: Vec<u32>,
    tick_ends: Vec<u32>,
    stops: usize,
}

impl Observer for DemoLifecycleObserver {
    fn interests(&self) -> Interests {
        Interests::DEMO_MESSAGE
            | Interests::TICK_START
            | Interests::TICK_END
            | Interests::REPLAY_END
    }

    fn on_demo_command(
        &mut self,
        ctx: &Context,
        msg_type: EDemoCommands,
        msg: &[u8],
    ) -> ObserverResult {
        self.demo_commands.push((msg_type, ctx.tick(), msg.len()));
        Ok(())
    }

    fn on_tick_start(&mut self, ctx: &Context) -> ObserverResult {
        self.tick_starts.push(ctx.tick());
        Ok(())
    }

    fn on_tick_end(&mut self, ctx: &Context) -> ObserverResult {
        self.tick_ends.push(ctx.tick());
        Ok(())
    }

    fn on_stop(&mut self, _ctx: &Context) -> ObserverResult {
        self.stops += 1;
        Ok(())
    }
}

#[test]
fn failed_jump_restores_observers_and_delta_processing() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemFullPacket, 5, vec![0xff]),
            (EDemoCommands::DemStop, 20, Vec::new()),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<DemoLifecycleObserver>();

    assert!(parser.jump_to_tick(10).is_err());
    assert!(!parser.skip_deltas);
    parser.run_to_end().unwrap();
    assert_eq!(observer.borrow().stops, 1);
}

#[test]
fn jump_processes_the_regular_packet_before_a_same_tick_snapshot() {
    let packet = |tick| {
        let tick = CNetMsgTick {
            tick: Some(tick),
            ..Default::default()
        }
        .encode_to_vec();
        CDemoPacket {
            data: Some(packet_data(&[(NetMessages::NetTick as i32, &tick)])),
        }
    };
    let snapshot = |tick| {
        crate::proto::CDemoFullPacket {
            string_table: None,
            packet: Some(packet(tick)),
        }
        .encode_to_vec()
    };
    let replay = replay_with_playback_ticks(
        30,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemFullPacket, 2, snapshot(102)),
            (EDemoCommands::DemPacket, 5, packet(105).encode_to_vec()),
            (EDemoCommands::DemPacket, 10, packet(110).encode_to_vec()),
            (EDemoCommands::DemFullPacket, 10, snapshot(110)),
            (EDemoCommands::DemPacket, 15, packet(115).encode_to_vec()),
            (EDemoCommands::DemStop, 30, Vec::new()),
        ],
    );
    let mut linear = Parser::from_reader(Cursor::new(&replay)).unwrap();
    linear.run_to_tick(10).unwrap();
    assert_eq!(linear.context().net_tick(), 110);

    for start in [None, Some(5), Some(15)] {
        let mut parser = Parser::from_reader(Cursor::new(&replay)).unwrap();
        if let Some(tick) = start {
            parser.jump_to_tick(tick).unwrap();
            assert_eq!(parser.context().net_tick(), tick + 100);
        }
        parser.jump_to_tick(10).unwrap();
        assert_eq!(parser.context().net_tick(), linear.context().net_tick());
        assert_eq!(parser.replay_position(), linear.replay_position());
        parser.jump_to_tick(10).unwrap();
        assert_eq!(parser.replay_position(), linear.replay_position());
        parser.run_to_tick(15).unwrap();
        assert_eq!(parser.context().net_tick(), 115);
    }
}

#[test]
fn parser_jump_to_zero_keeps_first_gameplay_tick_available() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, u32::MAX, sync_payload()),
            (EDemoCommands::DemPacket, 2, demo_packet_payload(&[])),
            (EDemoCommands::DemStop, 20, Vec::new()),
        ],
    );
    let mut parser = Parser::from_reader(std::io::Cursor::new(replay)).unwrap();

    parser.jump_to_tick(0).unwrap();
    assert_eq!(parser.context().tick(), 0);
    let start = parser.replay_position();

    parser.run_to_tick(2).unwrap();
    assert_eq!(parser.context().tick(), 2);
    assert!(parser.replay_position() > start);

    parser.jump_to_tick(0).unwrap();
    assert_eq!(parser.context().tick(), 0);
    assert_eq!(parser.replay_position(), start);
}

#[derive(Default)]
struct KeepEntities;

#[observer]
impl KeepEntities {
    #[on_entity]
    fn entity(&mut self, _: &Entity) -> ObserverResult {
        Ok(())
    }
}

fn baseline_entry(sequential: bool, key: &str, value: u8) -> Vec<u8> {
    let mut data = Vec::new();
    let mut bits = BitstreamWriter::new(&mut data);
    bits.write_bit(sequential).unwrap();
    if !sequential {
        bits.write_var_u32(0).unwrap();
    }
    bits.write_bit(true).unwrap();
    bits.write_bit(false).unwrap();
    for byte in key.bytes() {
        bits.write_bits(8, u64::from(byte)).unwrap();
    }
    bits.write_bits(8, 0).unwrap();
    bits.write_bit(true).unwrap();
    bits.write_bits(17, 1).unwrap();
    bits.write_bits(8, u64::from(value)).unwrap();
    bits.flush().unwrap();
    drop(bits);
    data
}

fn baseline_replay() -> Vec<u8> {
    let created = CSvcMsgCreateStringTable {
        name: Some("instancebaseline".into()),
        num_entries: Some(1),
        string_data: Some(baseline_entry(true, "0", 1)),
        ..Default::default()
    }
    .encode_to_vec();
    let updated = CSvcMsgUpdateStringTable {
        table_id: Some(0),
        num_changed_entries: Some(1),
        string_data: Some(baseline_entry(false, "1", 2)),
    }
    .encode_to_vec();
    replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                1,
                demo_packet_payload(&[(SvcMessages::SvcCreateStringTable as i32, &created)]),
            ),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&[(SvcMessages::SvcUpdateStringTable as i32, &updated)]),
            ),
            (EDemoCommands::DemStop, 10, Vec::new()),
        ],
    )
}

fn baseline_ids(parser: &Parser<'_>) -> Vec<i32> {
    let mut ids: Vec<i32> = parser.context.baselines.baselines.keys().copied().collect();
    ids.sort_unstable();
    ids
}

#[test]
#[should_panic(expected = "register entity observers before parsing begins")]
fn late_entity_observer_registration_panics() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.jump_to_tick(1).unwrap();
    parser.add_observer(KeepEntities);
}

#[test]
fn stateless_observers_can_register_after_a_jump() {
    use crate::prelude::*;

    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
            (EDemoCommands::DemStop, 10, Vec::new()),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.jump_to_tick(1).unwrap();

    #[derive(Default)]
    struct Ticks(u32);
    #[observer]
    impl Ticks {
        #[on_tick_start]
        fn tick(&mut self) -> ObserverResult {
            self.0 += 1;
            Ok(())
        }
    }

    let ticks = parser.register_observer::<Ticks>();
    parser.run_to_tick(5).unwrap();
    assert_eq!(ticks.borrow().0, 1);

    let mut tracked = Parser::from_slice(&replay).unwrap();
    tracked.register_observer::<KeepEntities>();
    tracked.jump_to_tick(1).unwrap();
    tracked.register_observer::<KeepEntities>();
}

#[test]
fn backward_jump_clears_baseline_state() {
    let replay = baseline_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.register_observer::<KeepEntities>();
    parser.jump_to_tick(5).unwrap();
    assert_eq!(baseline_ids(&parser), vec![0, 1]);
    parser
        .context
        .baselines
        .states
        .insert(1, crate::entity::field::FieldState::default());

    parser.jump_to_tick(1).unwrap();
    assert_eq!(baseline_ids(&parser), vec![0]);
    assert!(parser.context.baselines.states.is_empty());
}

#[test]
fn sequential_and_jumped_baselines_match() {
    let replay = baseline_replay();
    for tick in [1, 5] {
        let mut sequential = Parser::from_slice(&replay).unwrap();
        sequential.register_observer::<KeepEntities>();
        sequential.run_to_tick(tick).unwrap();

        let mut jumped = Parser::from_slice(&replay).unwrap();
        jumped.register_observer::<KeepEntities>();
        jumped.jump_to_tick(tick).unwrap();
        assert_eq!(baseline_ids(&sequential), baseline_ids(&jumped));
    }
}

#[test]
fn replacement_invalidates_the_decoded_baseline() {
    use crate::entity::field::{
        FieldDecoder, FieldModel, FieldState, FieldType, Serializer, SerializerField,
    };
    use crate::stream::reader::FieldReader;

    let mut serializer = Serializer::default();
    for name in ["first", "target", "last"] {
        serializer.fields.push(std::rc::Rc::new(SerializerField {
            var_name: name.into(),
            send_node: None,
            field_type: std::rc::Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
    }
    let serializer = std::rc::Rc::new(serializer);
    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    let path = serializer.get_path("target").unwrap();
    let decode = |input: u8| {
        let mut state = FieldState::default();
        FieldReader::default().read_fields(
            &mut SliceReader::new(&[input]),
            &serializer,
            &mut state,
        );
        state
    };
    let input = 0b1010_1000;
    let edited = input | (1 << 6);
    parser.context.baselines.add_baseline(0, vec![input].into());
    parser.context.baselines.states.insert(0, decode(input));
    parser
        .context
        .baselines
        .add_baseline(0, vec![edited].into());
    let encoded = parser.context.baselines.baselines[&0][0];
    let current = parser
        .context
        .baselines
        .states
        .entry(0)
        .or_insert_with(|| decode(encoded));
    assert_eq!(current.get_value(&path), decode(edited).get_value(&path));
    assert_ne!(
        decode(input).get_value(&path),
        decode(edited).get_value(&path)
    );
}

#[test]
fn stale_entity_handles_do_not_resolve_after_index_reuse() {
    use crate::error::EntityError;

    let class = crate::Class::new(0, "CTest".into(), Default::default());
    let mut entities = crate::Entities::default();
    let index = 66;
    entities.entities_vec[index] = Entity::new(index as u32, 341, class.into(), Default::default());
    let handle = entities.entities_vec[index].handle();
    assert_eq!(handle, 5_587_010);
    assert_eq!(
        entities.get_by_handle(handle as usize).unwrap().handle(),
        handle
    );
    assert!(entities.get_by_handle(index).is_err());

    let stale = handle ^ (2 << 14);
    assert_eq!(stale, 5_619_778);
    assert!(matches!(
        entities.get_by_handle(stale as usize),
        Err(EntityError::HandleNotFound(found)) if found == stale as usize
    ));

    entities.entities_vec[index].serial = 343;
    assert!(entities.get_by_handle(handle as usize).is_err());
    let reused = entities.entities_vec[index].handle();
    assert_eq!(
        entities.get_by_handle(reused as usize).unwrap().serial(),
        343
    );
}

#[test]
fn parser_run_to_end_dispatches_demo_tick_and_stop_observers() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&[(9999, &[1, 2, 3])]),
            ),
            (EDemoCommands::DemStop, 10, Vec::new()),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<DemoLifecycleObserver>();

    parser.run_to_end().unwrap();
    let observer = observer.borrow();

    assert_eq!(observer.tick_starts, vec![5, 10]);
    assert_eq!(observer.tick_ends, vec![5, 10]);
    assert_eq!(observer.stops, 1);
    assert_eq!(
        observer
            .demo_commands
            .iter()
            .map(|(msg_type, tick, _)| (*msg_type, *tick))
            .collect::<Vec<_>>(),
        vec![
            (EDemoCommands::DemFileInfo, u32::MAX),
            (EDemoCommands::DemSyncTick, u32::MAX),
            (EDemoCommands::DemPacket, 5),
            (EDemoCommands::DemStop, 10),
        ]
    );
}

#[test]
fn parser_run_to_tick_stops_after_target_tick() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
            (EDemoCommands::DemPacket, 10, demo_packet_payload(&[])),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<DemoLifecycleObserver>();

    parser.run_to_tick(5).unwrap();

    assert_eq!(parser.context().tick(), 5);
    assert_eq!(observer.borrow().tick_starts, vec![5]);
    assert_eq!(observer.borrow().tick_ends, vec![5]);
}

mod tick_boundary {
    use super::*;

    #[test]
    fn resume_before_the_first_gameplay_tick() {
        let replay = replay_with_playback_ticks(
            20,
            &[
                (EDemoCommands::DemSyncTick, 0, sync_payload()),
                (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
                (EDemoCommands::DemStop, 20, vec![]),
            ],
        );
        for jump in [false, true] {
            let mut parser = Parser::from_slice(&replay).unwrap();
            let observer = parser.register_observer::<DemoLifecycleObserver>();
            if jump {
                parser.jump_to_tick(2).unwrap();
            } else {
                parser.run_to_tick(2).unwrap();
            }
            parser.run_to_tick(5).unwrap();
            assert_eq!(parser.context().tick(), 5);
            let observer = observer.borrow();
            assert_eq!(observer.tick_starts, [5]);
            assert_eq!(observer.tick_ends, [5]);
            assert_eq!(observer.stops, 0);
        }
    }

    #[test]
    fn run_to_tick_processes_every_command_at_the_target_tick() {
        let first = demo_packet_payload(&[(1, &[1])]);
        let second = demo_packet_payload(&[(1, &[2, 2])]);
        let later = demo_packet_payload(&[(1, &[3])]);
        let replay = replay_with_playback_ticks(
            20,
            &[
                (EDemoCommands::DemSyncTick, 0, sync_payload()),
                (EDemoCommands::DemPacket, 5, first),
                (EDemoCommands::DemPacket, 5, second),
                (EDemoCommands::DemPacket, 10, later),
            ],
        );
        let mut parser = Parser::from_reader(Cursor::new(&replay)).unwrap();
        let observer = parser.register_observer::<DemoLifecycleObserver>();

        parser.run_to_tick(5).unwrap();
        let position = parser.replay_position();
        {
            let observer = observer.borrow();
            assert_eq!(observer.tick_starts, vec![5]);
            assert_eq!(observer.tick_ends, vec![5]);
            let packets: Vec<_> = observer
                .demo_commands
                .iter()
                .filter(|(kind, _, _)| *kind == EDemoCommands::DemPacket)
                .map(|(_, _, len)| *len)
                .collect();
            assert_eq!(packets.len(), 2);
        }

        parser.run_to_tick(10).unwrap();
        assert_eq!(observer.borrow().tick_ends, vec![5, 10]);

        let mut jumped = Parser::from_reader(Cursor::new(&replay)).unwrap();
        let silent = jumped.register_observer::<DemoLifecycleObserver>();
        jumped.jump_to_tick(5).unwrap();
        assert!(silent.borrow().demo_commands.is_empty());
        assert!(silent.borrow().tick_starts.is_empty());
        assert!(silent.borrow().tick_ends.is_empty());
        assert_eq!(jumped.replay_position(), position);

        jumped.run_to_tick(10).unwrap();
        assert_eq!(silent.borrow().tick_ends, vec![10]);

        silent.borrow_mut().demo_commands.clear();
        jumped.jump_to_tick(5).unwrap();
        assert!(silent.borrow().demo_commands.is_empty());
    }
}

#[derive(Default)]
struct PacketDispatchObserver {
    net_ticks: Vec<u32>,
    svc_messages: Vec<SvcMessages>,
    base_user_messages: Vec<(EBaseUserMessages, usize)>,
    #[cfg(feature = "dota")]
    dota_user_messages: Vec<(EDotaUserMessages, usize)>,
}

impl Observer for PacketDispatchObserver {
    fn interests(&self) -> Interests {
        let interests =
            Interests::NET_MESSAGE | Interests::SVC_MESSAGE | Interests::BASE_USER_MESSAGE;
        #[cfg(feature = "dota")]
        let interests = interests | Interests::DOTA_USER_MESSAGE;
        interests
    }

    fn on_net_message(
        &mut self,
        ctx: &Context,
        msg_type: NetMessages,
        _msg: &[u8],
    ) -> ObserverResult {
        assert_eq!(msg_type, NetMessages::NetTick);
        self.net_ticks.push(ctx.net_tick());
        Ok(())
    }

    fn on_svc_message(
        &mut self,
        ctx: &Context,
        msg_type: SvcMessages,
        _msg: &[u8],
    ) -> ObserverResult {
        self.svc_messages.push(msg_type);
        if msg_type == SvcMessages::SvcServerInfo {
            let expected_build = if cfg!(any(feature = "dota", feature = "deadlock")) {
                7777
            } else {
                0
            };
            assert_eq!(ctx.game_build(), expected_build);
        }
        Ok(())
    }

    fn on_base_user_message(
        &mut self,
        _ctx: &Context,
        msg_type: EBaseUserMessages,
        msg: &[u8],
    ) -> ObserverResult {
        self.base_user_messages.push((msg_type, msg.len()));
        Ok(())
    }

    #[cfg(feature = "dota")]
    fn on_dota_user_message(
        &mut self,
        _ctx: &Context,
        msg_type: EDotaUserMessages,
        msg: &[u8],
    ) -> ObserverResult {
        self.dota_user_messages.push((msg_type, msg.len()));
        Ok(())
    }
}

#[test]
fn parser_dispatches_packet_net_svc_base_and_dota_messages() {
    let game_dir = if cfg!(feature = "dota") {
        "/opt/srcds/dota/dota_v7777/dota"
    } else if cfg!(feature = "deadlock") {
        "/opt/srcds/deadlock/citadel_v7777/citadel"
    } else {
        "unknown7777/game"
    };
    let mut server_info = CSvcMsgServerInfo::default();
    server_info.max_classes = Some(128);
    server_info.game_dir = Some(game_dir.to_string());
    let server_info = server_info.encode_to_vec();
    let mut net_tick = CNetMsgTick::default();
    net_tick.tick = Some(42);
    let net_tick = net_tick.encode_to_vec();
    let mut say_text = CUserMessageSayText2::default();
    say_text.chat = Some(true);
    say_text.messagename = Some("hello".to_string());
    let say_text = say_text.encode_to_vec();
    #[cfg(feature = "dota")]
    let dota_chat = {
        let mut msg = CDotaUserMsgChatMessage::default();
        msg.source_player_id = Some(7);
        msg.message_text = Some("hi".to_string());
        msg.encode_to_vec()
    };
    #[cfg(feature = "dota")]
    let packet_messages = vec![
        (SvcMessages::SvcServerInfo as i32, server_info.as_slice()),
        (NetMessages::NetTick as i32, net_tick.as_slice()),
        (EBaseUserMessages::UmSayText2 as i32, say_text.as_slice()),
        (
            EDotaUserMessages::DotaUmChatMessage as i32,
            dota_chat.as_slice(),
        ),
    ];
    #[cfg(not(feature = "dota"))]
    let packet_messages = vec![
        (SvcMessages::SvcServerInfo as i32, server_info.as_slice()),
        (NetMessages::NetTick as i32, net_tick.as_slice()),
        (EBaseUserMessages::UmSayText2 as i32, say_text.as_slice()),
    ];

    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&packet_messages),
            ),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<PacketDispatchObserver>();

    parser.run_to_end().unwrap();
    let observer = observer.borrow();

    assert_eq!(observer.svc_messages, vec![SvcMessages::SvcServerInfo]);
    assert_eq!(observer.net_ticks, vec![42]);
    assert_eq!(
        observer.base_user_messages,
        vec![(EBaseUserMessages::UmSayText2, say_text.len())]
    );
    #[cfg(feature = "dota")]
    assert_eq!(
        observer.dota_user_messages,
        vec![(EDotaUserMessages::DotaUmChatMessage, dota_chat.len())]
    );
}

#[derive(Default)]
struct RawMessageMacroObserver {
    packet_ids: Vec<u32>,
    svc_messages: Vec<(SvcMessages, usize)>,
}

#[observer]
impl RawMessageMacroObserver {
    #[on_message]
    fn raw_packet(&mut self, id: u32, _payload: &[u8]) -> ObserverResult {
        self.packet_ids.push(id);
        Ok(())
    }

    #[on_message]
    fn raw_svc(&mut self, _ctx: &Context, msg_type: SvcMessages, payload: &[u8]) -> ObserverResult {
        self.svc_messages.push((msg_type, payload.len()));
        Ok(())
    }
}

#[test]
fn observer_macro_can_receive_raw_message_payloads() {
    let mut server_info = CSvcMsgServerInfo::default();
    server_info.max_classes = Some(128);
    server_info.game_dir = Some("unknown7777/game".to_string());
    let server_info = server_info.encode_to_vec();
    let mut net_tick = CNetMsgTick::default();
    net_tick.tick = Some(42);
    let net_tick = net_tick.encode_to_vec();

    let packet_messages = vec![
        (SvcMessages::SvcServerInfo as i32, server_info.as_slice()),
        (4095, &[1, 2][..]),
        (NetMessages::NetTick as i32, net_tick.as_slice()),
        (4095, &[][..]),
    ];
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&packet_messages),
            ),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<RawMessageMacroObserver>();

    parser.run_to_end().unwrap();

    let commands = crate::metadata::commands(&replay).unwrap();
    let packet = commands.last().unwrap();
    let data = crate::metadata::packet_data(packet.id, &packet.payload(&replay).unwrap())
        .unwrap()
        .unwrap();
    let frames: Vec<_> = crate::metadata::packet_messages(&data)
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        frames
            .iter()
            .map(|f| (f.id as i32, f.payload.as_slice()))
            .collect::<Vec<_>>(),
        packet_messages
    );
    assert_eq!(
        observer.borrow().packet_ids,
        frames.iter().map(|f| f.id).collect::<Vec<_>>()
    );
    assert_eq!(
        observer.borrow().svc_messages,
        vec![(SvcMessages::SvcServerInfo, server_info.len())]
    );
}

#[cfg(feature = "entity-field-updates")]
#[test]
fn observer_macro_supports_gated_field_updates() {
    struct CaptureFields(bool);

    #[observer]
    impl CaptureFields {
        #[crate::should_capture_entity_fields]
        fn capture(&self, _: &Entity) -> bool {
            self.0
        }

        #[crate::on_field_update]
        fn record_writes(&mut self, _: &[crate::metadata::EntityFieldUpdate]) -> ObserverResult {
            Ok(())
        }
    }

    assert_eq!(
        CaptureFields(false).interests(),
        Interests::ENTITY_STATE | Interests::ENTITY_FIELD_UPDATES
    );
    assert!(!CaptureFields(false).should_capture_entity_fields(&Entity::default()));
    assert!(CaptureFields(true).should_capture_entity_fields(&Entity::default()));
}

#[cfg(feature = "entity-field-updates")]
#[test]
fn observer_field_updates_accept_reexported_paths() {
    mod my_module {
        pub use crate::metadata::EntityFieldUpdate;
    }

    struct Reexported;
    #[observer]
    impl Reexported {
        #[crate::on_field_update]
        fn one(&mut self, _: &my_module::EntityFieldUpdate) -> ObserverResult {
            Ok(())
        }
    }

    struct ReexportedBatch;
    #[observer]
    impl ReexportedBatch {
        #[crate::on_field_update]
        fn batch(&mut self, _: &[my_module::EntityFieldUpdate]) -> ObserverResult {
            Ok(())
        }
    }

    let expected = Interests::ENTITY_STATE | Interests::ENTITY_FIELD_UPDATES;
    assert_eq!(Reexported.interests(), expected);
    assert_eq!(ReexportedBatch.interests(), expected);
}

#[cfg(feature = "entity-field-updates")]
#[test]
fn entity_capture_filter_defaults_and_shared_observer_forwarding() {
    struct SelectClasses;
    #[observer]
    impl SelectClasses {
        #[crate::should_capture_entity_fields]
        fn include(&self, entity: &Entity) -> bool {
            entity.class().name() == "CPlayerPawn"
        }

        #[crate::on_field_update]
        fn writes(&mut self, _: &[crate::metadata::EntityFieldUpdate]) -> ObserverResult {
            Ok(())
        }
    }
    struct Unfiltered;
    impl Observer for Unfiltered {}

    let excluded = Entity::default();
    let included = Entity {
        class: crate::Class::new(1, "CPlayerPawn".into(), Default::default()).into(),
        ..Default::default()
    };
    let shared = std::rc::Rc::new(std::cell::RefCell::new(SelectClasses));
    assert!(!shared.should_capture_entity_fields(&excluded));
    assert!(shared.should_capture_entity_fields(&included));
    assert!(Unfiltered.should_capture_entity_fields(&excluded));
    assert!(Unfiltered.should_capture_entity_fields(&included));
}

#[cfg(feature = "entity-field-updates")]
#[test]
fn observer_macro_filters_individual_field_updates() {
    use crate::metadata::EntityFieldUpdate;
    use crate::Class;

    #[derive(Default)]
    struct FieldObserver {
        batch_sizes: Vec<usize>,
        selected: Vec<String>,
    }

    #[observer]
    impl FieldObserver {
        #[crate::on_field_update]
        fn batch(&mut self, writes: &[EntityFieldUpdate]) -> ObserverResult {
            self.batch_sizes.push(writes.len());
            Ok(())
        }

        #[crate::on_field_update(
            class = starts_with("CPlayer"),
            field = all(ends_with("Health"), not(contains("Max")))
        )]
        fn single(&mut self, write: &EntityFieldUpdate, _: &Entity) -> ObserverResult {
            self.selected.push(write.name.clone());
            Ok(())
        }
    }

    let record = |name: &str| EntityFieldUpdate {
        path: vec![0],
        name: name.into(),
        field_type: "int32".into(),
        before: None,
        after: FieldValue::Signed32(5),
    };
    let writes = [
        record("m_iHealth"),
        record("m_iMaxHealth"),
        record("m_iMana"),
        record("m_stats.m_iHealth"),
    ];
    let ctx = Context::new(CDemoFileInfo::default());
    let entity = Entity {
        class: Class::new(0, "CPlayerPawn".into(), Default::default()).into(),
        ..Default::default()
    };
    let mut observer = FieldObserver::default();
    assert!(observer.should_capture_entity_fields(&Entity::default()));
    assert!(observer.field_capture_filter().is_none());
    observer
        .on_entity_field_updates(&ctx, &Entity::default(), &writes)
        .unwrap();
    assert!(observer.selected.is_empty());
    observer
        .on_entity_field_updates(&ctx, &entity, &writes)
        .unwrap();
    assert_eq!(observer.batch_sizes, [4, 4]);
    assert_eq!(observer.selected, ["m_iHealth", "m_stats.m_iHealth"]);
}

#[test]
fn observer_macro_supports_custom_interests() {
    struct SelectiveObserver(bool);

    #[observer]
    impl SelectiveObserver {
        #[crate::observer_interests]
        fn selected_interests(&self) -> Interests {
            if self.0 {
                Interests::RAW_PACKET_MESSAGE
            } else {
                Interests::empty()
            }
        }

        #[on_message]
        fn record_packet(&mut self, _: u32) -> ObserverResult {
            Ok(())
        }
    }

    assert!(SelectiveObserver(false).interests().is_empty());
    assert_eq!(
        SelectiveObserver(true).interests(),
        Interests::RAW_PACKET_MESSAGE
    );
}

#[test]
fn selected_full_packet_snapshot_dispatches_embedded_messages() {
    #[derive(Default)]
    struct SnapshotObserver {
        inspect_tick: Option<u32>,
        message_ids: Vec<u32>,
    }

    #[observer]
    impl SnapshotObserver {
        #[wants_full_packet_snapshot]
        fn inspect_snapshot(&self, ctx: &Context) -> bool {
            self.inspect_tick == Some(ctx.tick())
        }

        #[on_message]
        fn record_packet_message(&mut self, id: u32) -> ObserverResult {
            self.message_ids.push(id);
            Ok(())
        }
    }

    let full_packet = |id| {
        crate::proto::CDemoFullPacket {
            string_table: None,
            packet: Some(CDemoPacket {
                data: Some(packet_data(&[(id, &[])])),
            }),
        }
        .encode_to_vec()
    };
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemFullPacket, 5, full_packet(4094)),
            (EDemoCommands::DemFullPacket, 10, full_packet(4095)),
        ],
    );

    for inspect_tick in [None, Some(10)] {
        let mut parser = Parser::from_slice(&replay).unwrap();
        let lifecycle = parser.register_observer::<DemoLifecycleObserver>();
        let observer = parser.add_observer(SnapshotObserver {
            inspect_tick,
            ..Default::default()
        });
        parser.run_to_end().unwrap();
        let expected: &[u32] = if inspect_tick.is_some() {
            &[4094, 4095]
        } else {
            &[4094]
        };
        assert_eq!(observer.borrow().message_ids, expected);
        assert!(lifecycle.borrow().demo_commands.contains(&(
            EDemoCommands::DemFullPacket,
            10,
            full_packet(4095).len()
        )));
    }
}

#[derive(Default)]
struct AllModeObserver;

#[observer(all)]
impl AllModeObserver {}

#[derive(Default)]
struct UsesAllObserver;

#[observer]
#[source2_demo_macros::uses_all]
impl UsesAllObserver {}

#[derive(Default)]
struct UsesAllMethodObserver;

#[observer]
impl UsesAllMethodObserver {
    #[allow(dead_code)]
    #[source2_demo_macros::uses_all]
    fn enable_all(&mut self) {}
}

#[test]
fn observer_all_mode_and_uses_all_marker_enable_every_interest() {
    assert_eq!(AllModeObserver.interests(), Interests::all());
    assert_eq!(UsesAllObserver.interests(), Interests::all());
    assert_eq!(UsesAllMethodObserver.interests(), Interests::all());
}

#[derive(Default)]
struct GameEventObserver {
    base_events: Vec<EBaseGameEvents>,
    named_events: Vec<(i32, String, i32)>,
}

impl Observer for GameEventObserver {
    fn interests(&self) -> Interests {
        Interests::BASE_GAME_EVENT
    }

    fn on_base_game_event(
        &mut self,
        _ctx: &Context,
        msg_type: EBaseGameEvents,
        _msg: &[u8],
    ) -> ObserverResult {
        self.base_events.push(msg_type);
        Ok(())
    }

    fn on_game_event(&mut self, _ctx: &Context, ge: &GameEvent) -> ObserverResult {
        self.named_events.push((
            ge.id(),
            ge.name().to_string(),
            ge.get_value("score").unwrap().try_into().unwrap(),
        ));
        Ok(())
    }
}

#[test]
fn parser_builds_game_event_definitions_and_dispatches_named_events() {
    let list = CSvcMsgGameEventList {
        descriptors: vec![csvc_msg_game_event_list::DescriptorT {
            eventid: Some(12),
            name: Some("score_event".to_string()),
            keys: vec![csvc_msg_game_event_list::KeyT {
                r#type: Some(3),
                name: Some("score".to_string()),
            }],
        }],
    }
    .encode_to_vec();
    let mut key = csvc_msg_game_event::KeyT::default();
    key.r#type = Some(3);
    key.val_long = Some(9001);
    let mut event = CSvcMsgGameEvent::default();
    event.eventid = Some(12);
    event.keys = vec![key];
    let event = event.encode_to_vec();
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&[
                    (EBaseGameEvents::GeSource1LegacyGameEventList as i32, &list),
                    (EBaseGameEvents::GeSource1LegacyGameEvent as i32, &event),
                ]),
            ),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<GameEventObserver>();

    parser.run_to_end().unwrap();
    let observer = observer.borrow();

    assert_eq!(
        observer.base_events,
        vec![
            EBaseGameEvents::GeSource1LegacyGameEventList,
            EBaseGameEvents::GeSource1LegacyGameEvent,
        ]
    );
    assert_eq!(
        observer.named_events,
        vec![(12, "score_event".to_string(), 9001)]
    );
}

#[derive(Default)]
struct StringGameEventObserver {
    values: Vec<String>,
}

#[observer]
impl StringGameEventObserver {
    #[on_game_event]
    fn record_reason(&mut self, ge: &GameEvent) -> ObserverResult {
        let value: String = ge.get_value("reason")?.try_into()?;
        self.values.push(value);
        Ok(())
    }
}

#[test]
fn game_event_string_keys_accept_non_utf8_bytes() {
    let list = CSvcMsgGameEventList {
        descriptors: vec![csvc_msg_game_event_list::DescriptorT {
            eventid: Some(9),
            name: Some("player_disconnect".to_string()),
            keys: vec![csvc_msg_game_event_list::KeyT {
                r#type: Some(1),
                name: Some("reason".to_string()),
            }],
        }],
    }
    .encode_to_vec();

    // Invalid UTF-8 payload (same wire layout for protobuf string and bytes).
    let mut key = csvc_msg_game_event::KeyT::default();
    key.r#type = Some(1);
    key.val_string = Some(vec![0xC3, 0x28]);
    let mut event = CSvcMsgGameEvent::default();
    event.eventid = Some(9);
    event.keys = vec![key];
    let event = event.encode_to_vec();

    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (
                EDemoCommands::DemPacket,
                5,
                demo_packet_payload(&[
                    (EBaseGameEvents::GeSource1LegacyGameEventList as i32, &list),
                    (EBaseGameEvents::GeSource1LegacyGameEvent as i32, &event),
                ]),
            ),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<StringGameEventObserver>();

    parser.run_to_end().unwrap();
    assert_eq!(
        observer.borrow().values,
        vec![String::from_utf8_lossy(&[0xC3, 0x28]).into_owned()]
    );
}

struct FailingTickObserver;

impl Observer for FailingTickObserver {
    fn interests(&self) -> Interests {
        Interests::TICK_START
    }

    fn on_tick_start(&mut self, _ctx: &Context) -> ObserverResult {
        anyhow::bail!("tick failed")
    }
}

#[test]
fn parser_propagates_observer_errors() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.add_observer(FailingTickObserver);

    let err = parser.run_to_end().unwrap_err();
    assert!(matches!(err, ParserError::ObserverError(_)));
}

#[derive(Default)]
struct QualifiedAttributeObserver {
    ticks: usize,
}

#[source2_demo_macros::observer]
impl QualifiedAttributeObserver {
    #[source2_demo_macros::on_tick_start]
    fn tick_start(&mut self) -> ObserverResult {
        self.ticks += 1;
        Ok(())
    }
}

#[test]
fn observer_callbacks_accept_lifetimes_and_prelude_paths() {
    #[derive(Default)]
    struct Qualified(u8);
    #[observer]
    impl Qualified {
        #[crate::on_tick_start]
        fn tick(&mut self, _: &'_ source2_demo::prelude::Context) -> ObserverResult {
            self.0 += 1;
            Ok(())
        }

        #[on_entity]
        fn entity(
            &mut self,
            _: source2_demo::prelude::EntityEvents,
            _: &'_ source2_demo::prelude::Entity,
        ) -> ObserverResult {
            self.0 += 1;
            Ok(())
        }
    }

    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<Qualified>();
    parser.run_to_end().unwrap();
    assert_eq!(observer.borrow().0, 1);
}

#[test]
fn observer_macro_accepts_path_qualified_handler_attributes() {
    let replay = replay_with_playback_ticks(
        20,
        &[
            (EDemoCommands::DemSyncTick, 0, sync_payload()),
            (EDemoCommands::DemPacket, 5, demo_packet_payload(&[])),
        ],
    );
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.register_observer::<QualifiedAttributeObserver>();

    parser.run_to_end().unwrap();

    assert_eq!(observer.borrow().ticks, 1);
}

struct QualifiedAttributeRewriter;

#[source2_demo_macros::rewriter]
impl QualifiedAttributeRewriter {
    #[source2_demo_macros::rewrite_packet_message]
    fn drop_packet_message(
        &mut self,
        _msg_type: i32,
        _payload: &[u8],
    ) -> Result<MessageRewrite, ParserError> {
        Ok(MessageRewrite::Drop)
    }
}

#[test]
fn rewriter_callbacks_accept_prelude_entity_paths() {
    struct Qualified;
    #[rewriter]
    impl Qualified {
        #[rewrite_field(field = "x")]
        fn value(&mut self, _: &source2_demo::prelude::Entity, value: bool) -> bool {
            value
        }
    }

    assert!(Qualified
        .interests()
        .contains(RewriteInterests::ENTITY_FIELDS));
}

#[test]
fn rewriter_macro_accepts_path_qualified_handler_attributes() {
    assert!(QualifiedAttributeRewriter
        .interests()
        .contains(RewriteInterests::PACKET_MESSAGE));
}

#[test]
fn packet_message_encodes_decodes_and_replaces_protobuf_payload() {
    let mut original = CSvcMsgServerInfo::default();
    original.max_classes = Some(128);
    original.game_dir = Some("dota_v1234/game".to_string());
    let mut packet = PacketMessage::encoded(1, &original);

    let decoded: CSvcMsgServerInfo = packet.decode().unwrap();
    assert_eq!(decoded.max_classes(), 128);
    assert_eq!(decoded.game_dir(), "dota_v1234/game");

    let mut replacement = CSvcMsgServerInfo::default();
    replacement.max_classes = Some(256);
    replacement.game_dir = Some("dota_v5678/game".to_string());
    packet.replace_with(&replacement);

    let decoded: CSvcMsgServerInfo = packet.decode().unwrap();
    assert_eq!(decoded.max_classes(), 256);
    assert_eq!(decoded.game_dir(), "dota_v5678/game");
}

#[derive(Default)]
struct TypedFieldRewriter;

#[rewriter]
impl TypedFieldRewriter {
    #[rewrite_field(class = "", field = "m_iszPlayerName")]
    fn player_name(&mut self, _ctx: &Context, value: &str) -> String {
        format!("{value}_anon")
    }

    #[rewrite_field(class = "", field = any(starts_with("m_i"), contains("Score")))]
    fn integer_field(&mut self, value: i32) -> Option<i32> {
        Some(value + 1)
    }

    #[rewrite_field(class = "", field = not(ends_with("Keep")))]
    fn bool_field(&mut self, field_name: &str, value: bool) -> Option<bool> {
        if field_name.starts_with("m_b") {
            Some(!value)
        } else {
            None
        }
    }

    #[rewrite_field(class = "", field = "m_iState")]
    fn stateful_field(&mut self, _entity: &Entity, value: i32) -> i32 {
        value
    }

    #[rewrite_field(class = "")]
    fn class_field(&mut self, field_name: &str, value: &FieldValue) -> Option<FieldValue> {
        match (field_name, value) {
            ("m_nClassOnly", FieldValue::Signed32(value)) => {
                Some(FieldValue::Signed32(value + 100))
            }
            _ => None,
        }
    }
}

#[test]
fn rewrite_field_macro_supports_predicates_and_typed_values() {
    let ctx = Context::default();
    let entity = crate::Entity::default();
    let mut rewriter = TypedFieldRewriter;

    assert_eq!(
        DemoRewriter::replace_entity_field(
            &mut rewriter,
            &ctx,
            crate::EntityEvents::Updated,
            &entity,
            "m_iszPlayerName",
            &crate::FieldValue::String("Player".to_string()),
        ),
        Some(crate::FieldValue::String("Player_anon".to_string()))
    );
    assert_eq!(
        DemoRewriter::replace_entity_field(
            &mut rewriter,
            &ctx,
            crate::EntityEvents::Updated,
            &entity,
            "m_iScore",
            &crate::FieldValue::Signed32(10),
        ),
        Some(crate::FieldValue::Signed32(11))
    );
    assert_eq!(
        DemoRewriter::replace_entity_field(
            &mut rewriter,
            &ctx,
            crate::EntityEvents::Updated,
            &entity,
            "m_bVisible",
            &crate::FieldValue::Boolean(true),
        ),
        Some(crate::FieldValue::Boolean(false))
    );
    assert_eq!(
        DemoRewriter::replace_entity_field(
            &mut rewriter,
            &ctx,
            crate::EntityEvents::Updated,
            &entity,
            "m_bKeep",
            &crate::FieldValue::Boolean(true),
        ),
        None
    );
    assert_eq!(
        DemoRewriter::replace_entity_field(
            &mut rewriter,
            &ctx,
            crate::EntityEvents::Updated,
            &entity,
            "m_nClassOnly",
            &crate::FieldValue::Signed32(3),
        ),
        Some(crate::FieldValue::Signed32(103))
    );
}

#[derive(Default)]
struct AppendPacketMessage;

impl DemoRewriter for AppendPacketMessage {
    fn interests(&self) -> RewriteInterests {
        RewriteInterests::PACKET_MESSAGES
    }

    fn rewrite_packet_messages(
        &mut self,
        _ctx: &Context,
        _tick: u32,
        messages: &mut Vec<PacketMessage>,
    ) -> Result<(), ParserError> {
        messages.push(PacketMessage::new(11, [7, 8, 9]));
        Ok(())
    }
}

#[test]
fn registered_demo_rewriter_can_append_packet_message() {
    let replay = minimal_replay();
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);

    writer.add_rewriter(AppendPacketMessage);

    let input = packet_data(&[(7, &[1, 2, 3])]);
    let output = writer.rewrite_packet_data(0, &input, false).unwrap();
    let mut reader = SliceReader::new(&output);

    assert_eq!(reader.read_ubit_var(), 7);
    assert_eq!(reader.read_var_u32(), 3);
    assert_eq!(reader.read_bytes(3), [1, 2, 3]);
    assert_eq!(reader.read_ubit_var(), 11);
    assert_eq!(reader.read_var_u32(), 3);
    assert_eq!(reader.read_bytes(3), [7, 8, 9]);
    assert_eq!(reader.remaining_bytes(), 0);
}

struct ReplaceAndDropPacketMessages;

impl DemoRewriter for ReplaceAndDropPacketMessages {
    fn interests(&self) -> RewriteInterests {
        RewriteInterests::PACKET_MESSAGE
    }

    fn rewrite_packet_message(
        &mut self,
        _ctx: &Context,
        _tick: u32,
        msg_type: i32,
        _payload: &[u8],
    ) -> Result<MessageRewrite, ParserError> {
        match msg_type {
            7 => Ok(MessageRewrite::Replace(vec![9, 9])),
            8 => Ok(MessageRewrite::Drop),
            _ => Ok(MessageRewrite::Keep),
        }
    }
}

#[test]
fn packet_rewriter_can_replace_and_drop_individual_messages() {
    let replay = minimal_replay();
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);
    writer.add_rewriter(ReplaceAndDropPacketMessages);

    let input = packet_data(&[(7, &[1, 2, 3]), (8, &[4, 5]), (9, &[6])]);
    let output = writer.rewrite_packet_data(0, &input, false).unwrap();

    assert_eq!(
        decode_packet_data(&output),
        vec![(7, vec![9, 9]), (9, vec![6])]
    );
}

struct ReplacePacketList;

impl DemoRewriter for ReplacePacketList {
    fn interests(&self) -> RewriteInterests {
        RewriteInterests::PACKET_MESSAGES
    }

    fn rewrite_packet_messages(
        &mut self,
        _ctx: &Context,
        _tick: u32,
        messages: &mut Vec<PacketMessage>,
    ) -> Result<(), ParserError> {
        messages.clear();
        messages.push(PacketMessage::new(100, [1]));
        messages.push(PacketMessage::new(101, [2, 3]));
        Ok(())
    }
}

#[test]
fn packet_list_rewriter_can_replace_entire_packet_contents() {
    let replay = minimal_replay();
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);
    writer.add_rewriter(ReplacePacketList);

    let input = packet_data(&[(7, &[1, 2, 3])]);
    let output = writer.rewrite_packet_data(0, &input, false).unwrap();

    assert_eq!(
        decode_packet_data(&output),
        vec![(100, vec![1]), (101, vec![2, 3])]
    );
}

#[derive(Default)]
struct CountingPacketRewriter {
    packets: usize,
}

impl DemoRewriter for CountingPacketRewriter {
    fn interests(&self) -> RewriteInterests {
        RewriteInterests::PACKET_MESSAGES
    }

    fn rewrite_packet_messages(
        &mut self,
        _ctx: &Context,
        _tick: u32,
        messages: &mut Vec<PacketMessage>,
    ) -> Result<(), ParserError> {
        self.packets += messages.len();
        Ok(())
    }
}

#[test]
fn registered_rewriter_returns_rewriter_state_handle() {
    let replay = minimal_replay();
    let parser = Parser::from_slice(&replay).unwrap();
    let output = Cursor::new(Vec::new());
    let mut writer = DemoWriter::new(parser, output);

    let rewriter = writer.register_rewriter::<CountingPacketRewriter>();

    let input = packet_data(&[(7, &[1, 2, 3])]);
    writer.rewrite_packet_data(0, &input, false).unwrap();

    assert_eq!(rewriter.borrow().packets, 1);
}

#[derive(Default)]
struct ContextAwarePacketRewriter {
    context_tick: u32,
    typed_msg_type: i32,
}

#[rewriter]
impl ContextAwarePacketRewriter {
    #[rewrite_packet_message]
    fn packet_with_context(
        &mut self,
        ctx: &Context,
        _tick: u32,
        _msg_type: i32,
        _payload: &[u8],
    ) -> Result<MessageRewrite, ParserError> {
        self.context_tick = ctx.tick();
        Ok(MessageRewrite::Keep)
    }

    #[rewrite_packet_message]
    fn typed_packet_with_msg_type(
        &mut self,
        _message: CNetMsgTick,
        msg_type: i32,
    ) -> Result<MessageRewrite, ParserError> {
        self.typed_msg_type = msg_type;
        Ok(MessageRewrite::Keep)
    }
}

#[test]
fn writer_macro_packet_callback_can_receive_context() {
    let mut ctx = Context::default();
    ctx.tick = 77;
    let mut rewriter = ContextAwarePacketRewriter::default();

    DemoRewriter::rewrite_packet_message(&mut rewriter, &ctx, 77, 9, &[]).unwrap();

    assert_eq!(rewriter.context_tick, 77);
}

#[test]
fn writer_macro_typed_packet_callback_can_receive_msg_type() {
    let ctx = Context::default();
    let mut rewriter = ContextAwarePacketRewriter::default();
    let payload = CNetMsgTick::default().encode_to_vec();

    DemoRewriter::rewrite_packet_message(
        &mut rewriter,
        &ctx,
        77,
        NetMessages::NetTick as i32,
        &payload,
    )
    .unwrap();

    assert_eq!(rewriter.typed_msg_type, NetMessages::NetTick as i32);
}

#[test]
fn keep_preserves_original_snappy_encoding() {
    struct Keep;
    impl DemoRewriter for Keep {
        fn interests(&self) -> RewriteInterests {
            RewriteInterests::DEMO_MESSAGE
        }
    }
    let mut replay = minimal_replay();
    // Two separate literal runs for "ab" are valid but differ from encoder output.
    replay.extend_from_slice(&[
        (EDemoCommands::DemConsoleCmd as u8) | (EDemoCommands::DemIsCompressed as u8),
        0,
        5,
        2,
        0,
        b'a',
        0,
        b'b',
    ]);
    let mut writer = DemoWriter::from_slice(&replay, Cursor::new(Vec::new())).unwrap();
    writer.add_rewriter(Keep);
    writer.run().unwrap();
    assert_eq!(writer.into_parts().1.into_inner(), replay);
}

#[test]
fn sparse_edits_preserve_unaligned_runs_and_allow_empty_packets() {
    let replay = minimal_replay();
    let mut writer = DemoWriter::from_slice(&replay, Cursor::new(Vec::new())).unwrap();
    writer.add_rewriter(ReplaceAndDropPacketMessages);
    let input = packet_data(&[
        (1, &[1]),
        (2, &[2]),
        (8, &[]),
        (3, &[3]),
        (7, &[4]),
        (4, &[5]),
        (8, &[6]),
    ]);
    let expected = packet_data(&[(1, &[1]), (2, &[2]), (3, &[3]), (7, &[9, 9]), (4, &[5])]);
    assert_eq!(
        writer.rewrite_packet_data(0, &input, false).unwrap(),
        expected
    );
    let drops = packet_data(&[(8, &[1]), (8, &[2])]);
    assert!(writer
        .rewrite_packet_data(0, &drops, false)
        .unwrap()
        .is_empty());
}

#[test]
fn missing_file_info_is_an_error_for_both_readers() {
    let replay = replay_with_messages(&[]);
    assert!(matches!(
        Parser::from_slice(&replay),
        Err(ParserError::ReplayEncodingError)
    ));
    assert!(matches!(
        Parser::from_reader(Cursor::new(replay)),
        Err(ParserError::ReplayEncodingError)
    ));
}

#[test]
fn registered_callbacks_share_state_and_chain_replacements_in_order() {
    struct Append {
        byte: u8,
        outer_calls: usize,
        packet_calls: usize,
    }
    impl DemoRewriter for Append {
        fn interests(&self) -> RewriteInterests {
            RewriteInterests::DEMO_MESSAGE | RewriteInterests::PACKET_MESSAGE
        }

        fn rewrite_demo_message(
            &mut self,
            _: &Context,
            _: u32,
            _: EDemoCommands,
            _: &[u8],
        ) -> Result<MessageRewrite, ParserError> {
            self.outer_calls += 1;
            Ok(MessageRewrite::Keep)
        }

        fn rewrite_packet_message(
            &mut self,
            _: &Context,
            _: u32,
            _: i32,
            payload: &[u8],
        ) -> Result<MessageRewrite, ParserError> {
            self.packet_calls += 1;
            let mut bytes = payload.to_vec();
            bytes.push(self.byte);
            Ok(MessageRewrite::Replace(bytes))
        }
    }
    let mut replay = minimal_replay();
    for tick in [1, 2] {
        write_demo_message_with_compression(
            &mut replay,
            EDemoCommands::DemPacket,
            tick,
            &demo_packet_payload(&[(9, &[0])]),
            true,
        )
        .unwrap();
    }
    let mut writer = DemoWriter::from_reader(Cursor::new(replay), Cursor::new(Vec::new())).unwrap();
    let handles = [1, 2].map(|byte| {
        writer.add_rewriter(Append {
            byte,
            outer_calls: 0,
            packet_calls: 0,
        })
    });
    writer.run().unwrap();
    for handle in handles {
        let handler = handle.borrow();
        assert_eq!((handler.outer_calls, handler.packet_calls), (3, 2));
    }
    let output = writer.into_parts().1.into_inner();
    let mut reader = SliceReader::new(&output[16..]);
    reader.read_next_message().unwrap().unwrap();
    for tick in [1, 2] {
        let message = reader.read_next_message().unwrap().unwrap();
        assert_eq!(message.tick, tick);
        assert!(message.compressed);
        let packet = CDemoPacket::decode(message.buf.as_slice()).unwrap();
        assert_eq!(decode_packet_data(packet.data()), vec![(9, vec![0, 1, 2])]);
    }
}

#[test]
fn command_readers_agree_across_short_reads_and_seeks() {
    use crate::stream::reader::{OuterMessage, SeekableReader};
    use std::io::{self, Read, Seek, SeekFrom};

    struct Chunked<'a>(Cursor<&'a [u8]>);
    impl Read for Chunked<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let len = buf.len().min(7);
            self.0.read(&mut buf[..len])
        }
    }
    impl Seek for Chunked<'_> {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.0.seek(pos)
        }
    }

    let mut data = Vec::new();
    let mut offsets = Vec::new();
    let mut state = 1u32;
    let large: Vec<u8> = (0..100_000)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        })
        .collect();
    let cases = [
        (u32::MAX, false, &large[..2]),
        (128, true, &large[..]),
        (129, false, &large[..]),
        (130, true, &large[..3]),
        (131, false, &large[..0]),
    ];
    for (tick, compressed, payload) in cases {
        offsets.push(data.len());
        write_demo_message_with_compression(
            &mut data,
            EDemoCommands::DemPacket,
            tick,
            payload,
            compressed,
        )
        .unwrap();
    }
    let mut slice = SliceReader::new(&data);
    let mut stream = SeekableReader::new(Chunked(Cursor::new(&data))).unwrap();
    let mut message = OuterMessage::default();
    for (i, (tick, compressed, payload)) in cases.into_iter().enumerate() {
        if tick != u32::MAX {
            let previous = message.buf.clone();
            assert!(!stream.read_next_through(&mut message, tick - 1).unwrap());
            assert!(!slice.read_next_through(&mut message, tick - 1).unwrap());
            assert_eq!(message.buf, previous);
            assert_eq!(slice.command_position(), offsets[i]);
        }
        assert_eq!(stream.command_position(), offsets[i]);
        assert!(stream.read_next_into(&mut message).unwrap());
        let expected = slice.read_next_message().unwrap().unwrap();
        assert_eq!(message.msg_type, expected.msg_type);
        assert_eq!((message.tick, message.compressed), (tick, compressed));
        assert_eq!(message.buf, payload);
        assert_eq!(message.buf, expected.buf);
        assert_eq!(stream.command_position(), slice.command_position());
    }
    assert!(!stream.read_next_into(&mut message).unwrap());
    stream.seek_command(offsets[1]).unwrap();
    assert!(stream.read_next_into(&mut message).unwrap());
    assert_eq!(message.buf, large);
}

#[test]
fn packet_payload_borrows_the_single_field_and_handles_extra_fields() {
    use crate::stream::reader::packet_payload;
    use std::borrow::Cow;
    let bytes = demo_packet_payload(&[(17, &[42; 256])]);
    let expected = packet_data(&[(17, &[42; 256])]);
    assert!(matches!(packet_payload(&bytes).unwrap(),Cow::Borrowed(data) if data==expected));
    for extended in [
        [&[8, 1][..], &bytes].concat(),
        [&bytes[..], &[8, 1]].concat(),
    ] {
        assert_eq!(packet_payload(&extended).unwrap().as_ref(), expected);
    }
}

#[test]
fn compact_field_path_supports_all_seven_components() {
    use crate::entity::field::FieldPath;
    assert_eq!(std::mem::size_of::<FieldPath>(), 16);
    let mut path = FieldPath::default();
    path.inc_curr(1);
    for index in 1..=6 {
        path.push(index);
    }
    assert_eq!(path.path, [0, 1, 2, 3, 4, 5, 6]);
    path.pop(6);
    path.inc_curr(2);
    path.push(9);
    assert_eq!(&path.path[..=path.last_index()], &[2, 9]);
}

#[test]
fn batched_field_writes_preserve_baseline_and_apply_in_order() {
    use crate::entity::field::{FieldPath, FieldState};
    let mut root = FieldPath::default();
    root.inc_curr(1);
    let mut child = root;
    child.push(5);
    let mut nested = child;
    nested.push(7);
    let mut baseline = FieldState::default();
    baseline.set(&root, FieldValue::Boolean(true), false);
    baseline.set(&child, FieldValue::String("original".into()), false);
    let mut entity = baseline.clone();
    let mut n = 0;
    entity.set_fields(&[], |_| unreachable!());
    entity.set_fields(&[child, nested, root, child], |_| {
        n += 1;
        (FieldValue::Signed32(n), false)
    });
    assert_eq!(entity.get_value(&root), Some(&FieldValue::Signed32(3)));
    assert_eq!(entity.get_value(&child), Some(&FieldValue::Signed32(4)));
    assert_eq!(entity.get_value(&nested), Some(&FieldValue::Signed32(2)));
    assert_eq!(baseline.get_value(&root), Some(&FieldValue::Boolean(true)));
    assert_eq!(
        baseline.get_value(&child),
        Some(&FieldValue::String("original".into()))
    );
    assert!(baseline.get_state(&nested).is_none());
}

#[test]
fn captured_writes_observe_each_previous_value_without_changing_the_baseline() {
    use crate::entity::field::{FieldPath, FieldState};
    let mut path = FieldPath::default();
    path.inc_curr(1);
    path.push(3);
    let mut baseline = FieldState::default();
    baseline.set(&path, FieldValue::String("original".into()), false);
    let mut entity = baseline.clone();
    let mut writes = Vec::new();
    let mut values = ["first", "second"].into_iter();
    entity.set_fields_with(
        &[path, path],
        |_| (FieldValue::String(values.next().unwrap().into()), false),
        |_, previous, value| writes.push((previous.take(), value.clone())),
    );
    assert_eq!(writes[0].0.as_ref(), baseline.get_value(&path));
    assert_eq!(writes[0].1, FieldValue::String("first".into()));
    assert_eq!(writes[1].0.as_ref(), Some(&writes[0].1));
    assert_eq!(writes[1].1, FieldValue::String("second".into()));
    assert_eq!(entity.get_value(&path), Some(&writes[1].1));
    assert_eq!(
        baseline.get_value(&path),
        Some(&FieldValue::String("original".into()))
    );
}

#[test]
fn field_decoder_distinguishes_container_and_element_paths() {
    use crate::entity::field::{
        FieldDecoder, FieldModel, FieldPath, FieldType, Serializer, SerializerField,
    };
    use std::rc::Rc;
    fn field(model: FieldModel, decoder: FieldDecoder) -> Rc<SerializerField> {
        Rc::new(SerializerField {
            var_name: "test".into(),
            send_node: None,
            field_type: Rc::new(FieldType::new("uint32")),
            model,
            decoder,
        })
    }
    let mut element_type = FieldType::new("uint32");
    element_type.generic = Some(Box::new(FieldType::new("int8")));
    let mut inner = Serializer::default();
    inner.fields.push(Rc::new(SerializerField {
        var_name: "test".into(),
        send_node: None,
        field_type: Rc::new(element_type),
        model: FieldModel::ValueVector(FieldDecoder::Signed32),
        decoder: FieldDecoder::Unsigned32,
    }));
    let inner = Rc::new(inner);
    let mut serializer = Serializer::default();
    serializer.fields.push(field(
        FieldModel::Pointer(inner.clone()),
        FieldDecoder::Boolean,
    ));
    serializer
        .fields
        .push(field(FieldModel::Vector(inner), FieldDecoder::Signed16));
    let mut path = FieldPath::default();
    let check = |path: &FieldPath,
                 name: &str,
                 type_name: &str,
                 decoder: fn(&FieldDecoder, bool) -> bool| {
        assert_eq!(serializer.get_name(path).as_ref(), name);
        assert_eq!(serializer.get_type(path).base.as_ref(), type_name);
        let (found, container) = serializer.get_decoder(path);
        assert!(decoder(found, container));
    };
    path.inc_curr(1);
    check(&path, "test", "uint32", |decoder, container| {
        matches!(decoder, FieldDecoder::Boolean) && container
    });
    path.push(0);
    check(&path, "test.test", "uint32", |decoder, container| {
        matches!(decoder, FieldDecoder::Unsigned32) && container
    });
    path.push(2);
    check(&path, "test.test.0002", "int8", |decoder, container| {
        matches!(decoder, FieldDecoder::Signed32) && !container
    });
    path.pop(2);
    path.inc_curr(1);
    check(&path, "test", "uint32", |decoder, container| {
        matches!(decoder, FieldDecoder::Signed16) && container
    });
    path.push(12);
    check(&path, "test.0012", "uint32", |decoder, container| {
        matches!(decoder, FieldDecoder::Signed16) && !container
    });
    path.push(0);
    check(&path, "test.0012.test", "uint32", |decoder, container| {
        matches!(decoder, FieldDecoder::Unsigned32) && container
    });
    path.push(3);
    check(
        &path,
        "test.0012.test.0003",
        "int8",
        |decoder, container| matches!(decoder, FieldDecoder::Signed32) && !container,
    );
}

mod field_names {
    use crate::entity::field::{FieldDecoder, FieldModel, FieldType, Serializer, SerializerField};
    use std::rc::Rc;

    fn field(name: &str, model: FieldModel) -> Rc<SerializerField> {
        Rc::new(SerializerField {
            var_name: name.into(),
            send_node: None,
            field_type: Rc::new(FieldType::new("uint32")),
            model,
            decoder: FieldDecoder::Unsigned32,
        })
    }

    fn schema() -> Rc<Serializer> {
        let mut child = Serializer::default();
        child.fields.push(field("hp", FieldModel::Value));
        let mut serializer = Serializer::default();
        serializer
            .fields
            .push(field("players", FieldModel::Vector(Rc::new(child))));
        serializer.fields.push(field("items", FieldModel::Array));
        Rc::new(serializer)
    }

    #[cfg(feature = "entity-field-selection")]
    #[test]
    fn nested_selection_combines_wildcards_fixed_indices_and_pointer_state() {
        use crate::entity::field::FieldSet;
        use crate::parser::FieldSelection;
        use crate::Class;
        crate::fields! {
            pub Players {
                health[player]: u32 = "players.*.body.hp",
                slot[player]: u32 = "players.*.items.0003",
                special[slot]: u32 = "players.0002.items.*",
                missing: u32 = "players.0001.unknown",
            }
        }
        let mut body = Serializer::default();
        body.fields.push(field("hp", FieldModel::Value));
        body.fields.push(field("other", FieldModel::Value));
        let mut player = Serializer::default();
        player
            .fields
            .push(field("body", FieldModel::Pointer(body.into())));
        player.fields.push(field("items", FieldModel::Array));
        player.fields.push(field("untracked", FieldModel::Value));
        let mut schema = Serializer::default();
        schema
            .fields
            .push(field("players", FieldModel::Vector(player.into())));
        let class = Class::new(1, "Team".into(), schema.into());
        let mask = class.selection_mask(&[FieldSelection {
            roots: None,
            sets: &[(|_| true, Players::COMPILED)],
        }]);
        let entity = crate::Entity::new(0, 1, class.into(), Default::default());
        let readers = Players::get(&entity);
        assert_eq!(readers.health(0), None);
        assert_eq!(readers.slot(0), None);
        assert_eq!(readers.special(0), None);
        assert_eq!(readers.missing(), None);
        let players = |path: &[u16]| {
            let mut fp = crate::entity::field::FieldPath::default();
            fp.path[0] = 0;
            for &index in path {
                fp.push(index);
            }
            mask.retains(&fp)
        };
        assert!(players(&[]));
        for player in [0, 2, 500] {
            assert!(players(&[player, 0]));
            assert!(players(&[player, 0, 0]));
            assert!(!players(&[player, 0, 1]));
            assert!(players(&[player, 1, 3]));
            assert_eq!(players(&[player, 1, 4]), player == 2);
            assert!(!players(&[player, 2]));
        }
    }

    #[cfg(feature = "entity-field-selection")]
    #[test]
    fn selection_can_end_at_a_structured_vector_element() {
        use crate::entity::field::FieldSet;
        use crate::parser::FieldSelection;
        use crate::{Class, Entity};
        crate::fields! {
            Fixed {
                row: u32 = "players.0003",
                health[player]: u32 = "players.*.hp",
            }
        }
        crate::fields! { All { row[player]: u32 = "players.*" } }
        let mut child = Serializer::default();
        child.fields.push(field("hp", FieldModel::Value));
        child.fields.push(field("items", FieldModel::Array));
        let mut schema = Serializer::default();
        schema
            .fields
            .push(field("players", FieldModel::Vector(child.into())));
        let class = Rc::new(Class::new(1, "Team".into(), schema.into()));
        let fixed = class.selection_mask(&[FieldSelection {
            roots: None,
            sets: &[(|_| true, Fixed::COMPILED)],
        }]);
        let all = class.selection_mask(&[FieldSelection {
            roots: None,
            sets: &[(|_| true, All::COMPILED)],
        }]);
        for name in [
            "players",
            "players.0001.hp",
            "players.0003.hp",
            "players.0003.items.0001",
        ] {
            let path = class.serializer.get_path(name).unwrap();
            assert!(fixed.retains(&path));
            assert!(all.retains(&path));
        }
        let other = class
            .serializer
            .get_path("players.0001.items.0001")
            .unwrap();
        assert!(!fixed.retains(&other));
        assert!(all.retains(&other));
        let entity = Entity::new(0, 1, class.clone(), Default::default());
        assert_eq!(Fixed::get(&entity).row(), None);
        assert_eq!(Fixed::get(&entity).health(3), None);
        assert_eq!(All::get(&entity).row(1), None);
    }

    #[cfg(feature = "entity-field-selection")]
    #[test]
    fn selected_value_vector_truncates_without_mutating_the_baseline() {
        use crate::entity::field::FieldSet;
        use crate::entity::field::FieldState;
        use crate::parser::FieldSelection;
        use crate::{Class, Entity, FieldValue};
        crate::fields! { Slots { item: u32 = "items.0003" } }
        let mut schema = Serializer::default();
        schema.fields.push(field(
            "items",
            FieldModel::ValueVector(FieldDecoder::Unsigned32),
        ));
        let class = Rc::new(Class::new(1, "Team".into(), schema.into()));
        let mask = class.selection_mask(&[FieldSelection {
            roots: None,
            sets: &[(|_| true, Slots::COMPILED)],
        }]);
        let len = class.serializer.get_path("items").unwrap();
        let item = class.serializer.get_path("items.0003").unwrap();
        assert!(mask.retains(&len) && mask.retains(&item));
        assert!(!mask.retains(&class.serializer.get_path("items.0002").unwrap()));
        let mut baseline = FieldState::default();
        baseline.set(
            &item,
            FieldValue::Unsigned32(7),
            class.serializer.get_decoder(&item).1,
        );
        for length in [0, 2] {
            let mut entity = Entity::new(0, 1, class.clone(), baseline.clone());
            assert_eq!(Slots::get(&entity).item(), Some(7));
            for n in [length, 5] {
                entity.state.set(
                    &len,
                    FieldValue::Unsigned32(n),
                    class.serializer.get_decoder(&len).1,
                );
                assert_eq!(Slots::get(&entity).item(), None);
            }
        }
    }

    #[cfg(feature = "entity-field-selection")]
    #[test]
    fn nested_selection_skips_siblings_and_preserves_payload_alignment() {
        use crate::entity::field::FieldSet;
        use crate::entity::field::FieldState;
        use crate::parser::FieldSelection;
        use crate::stream::reader::{BitsReader, FieldReader, SliceReader};
        use crate::{Class, Entity};

        crate::fields! { Position { y: u32 = "body.y" } }
        let mut body = Serializer::default();
        for name in ["x", "y", "z"] {
            body.fields.push(field(name, FieldModel::Value));
        }
        let mut schema = Serializer::default();
        schema
            .fields
            .push(field("body", FieldModel::Pointer(body.into())));
        let mut class = Class::new(1, "Pawn".into(), schema.into());
        let position = || FieldSelection {
            roots: None,
            sets: &[(|_| true, Position::COMPILED)],
        };
        let entire = || FieldSelection {
            roots: Some(|_, name, _| name == "body"),
            sets: &[],
        };
        let z = class.serializer.get_path("body.z").unwrap();
        for filters in [[position(), entire()], [entire(), position()]] {
            assert!(class.selection_mask(&filters).retains(&z));
        }
        class.selected = Some(class.selection_mask(&[position()]));
        let class = Rc::new(class);
        let mut decoder = FieldReader::default();
        for bits in [None, Some(36)] {
            // PushOneLeftDeltaOneRightZero, two PlusOne codes, Finish, three varints.
            let mut reader = SliceReader::new(&[0x5b, 0x14, 0x20, 0x30, 0x50]);
            let mut state = FieldState::default();
            let mut writes = Vec::new();
            decoder.read_fields_with(&mut reader, &class, &mut state, bits, |path, _, _| {
                writes.push(path.as_slice().to_vec())
            });
            assert_eq!(writes, [vec![0, 1]]);
            assert_eq!(reader.read_bits(4), 5);
            assert!(state
                .get_value(&class.serializer.get_path("body.x").unwrap())
                .is_none());
            assert!(state
                .get_value(&class.serializer.get_path("body.z").unwrap())
                .is_none());
            let entity = Entity::new(0, 1, class.clone(), state);
            assert_eq!(Position::get(&entity).y(), Some(2));
        }
    }

    #[test]
    fn nested_player_fields_follow_wildcards_in_path_order() {
        use crate::{Class, Entity, FieldValue};

        crate::fields! {
            Players {
                resource[player, event, slot]: u32 =
                    "m_vecPlayerTeamData.*.m_vecPlayerEventData.*.m_vecPeriodicResources.*.m_unPeriodicResourceID",
                fixed[player, slot]: u32 =
                    "m_vecPlayerTeamData.*.m_vecPlayerEventData.0001.m_vecPeriodicResources.*.m_unPeriodicResourceID",
                suggested[player, slot]: u32 = "m_vecPlayerTeamData.*.m_nSuggestedHeroes.*",
            }
        }

        let mut resource = Serializer::default();
        resource
            .fields
            .push(field("m_unPeriodicResourceID", FieldModel::Value));
        let mut event = Serializer::default();
        event.fields.push(field(
            "m_vecPeriodicResources",
            FieldModel::Vector(resource.into()),
        ));
        let mut player = Serializer::default();
        player.fields.push(field(
            "m_vecPlayerEventData",
            FieldModel::Vector(event.into()),
        ));
        player
            .fields
            .push(field("m_nSuggestedHeroes", FieldModel::Array));
        let mut schema = Serializer::default();
        schema.fields.push(field(
            "m_vecPlayerTeamData",
            FieldModel::Vector(player.into()),
        ));
        let schema = Rc::new(schema);
        let class = Rc::new(Class::new(1, "CDOTA_PlayerResource".into(), schema.clone()));
        let mut entity = Entity::new(1, 1, class, Default::default());
        let path = schema.get_path("m_vecPlayerTeamData.0003.m_vecPlayerEventData.0001.m_vecPeriodicResources.0002.m_unPeriodicResourceID").unwrap();
        assert_eq!(path.as_slice(), &[0, 3, 0, 1, 0, 2, 0]);
        entity.state.set(&path, FieldValue::Unsigned32(15), false);
        let readers = Players::get(&entity);
        assert_eq!(readers.resource(3, 1, 2), Some(15));
        assert_eq!(readers.fixed(3, 2), Some(15));
        assert_eq!(readers.resource(3, 2, 1), None);
        assert_eq!(readers.resource(3, 65537, 2), None);
        drop(readers);
        let suggestion = schema
            .get_path("m_vecPlayerTeamData.0003.m_nSuggestedHeroes.0002")
            .unwrap();
        entity
            .state
            .set(&suggestion, FieldValue::Unsigned32(42), false);
        assert_eq!(Players::get(&entity).suggested(3, 2), Some(42));
        let events = schema
            .get_path("m_vecPlayerTeamData.0003.m_vecPlayerEventData")
            .unwrap();
        entity.state.set(&events, FieldValue::Unsigned32(1), true);
        let readers = Players::get(&entity);
        assert_eq!(readers.resource(3, 1, 2), None);
        assert_eq!(readers.suggested(3, 2), Some(42));
    }

    #[test]
    fn invalid_property_paths_return_errors() {
        let serializer = schema();
        for name in [
            "players.",
            "players.0001",
            "players.abcd.hp",
            "players.0001.hp.extra",
            "items.65536",
            "items.x",
        ] {
            assert!(serializer.get_path(name).is_err(), "{name}");
        }
        assert_eq!(
            serializer.get_path("players.0001.hp").unwrap().as_slice(),
            &[0, 1, 0]
        );
    }

    #[test]
    fn declared_fields_read_scalar_and_indexed_values() {
        use crate::{Class, Entity, FieldValue};

        crate::fields! {
            /// Test declaration
            pub(super) Readers {
                /// A fixed index
                first: u32 = "items.0001",
                hp[index]: u32 = "players.*.hp",
                missing: bool = "absent",
            }
        }
        let schema = schema();
        let class = Rc::new(Class::new(1, "Team".into(), schema.clone()));
        let mut entity = Entity::new(1, 1, class, Default::default());
        for (name, value) in [("items.0001", 6), ("players.0002.hp", 42)] {
            entity.state.set(
                &schema.get_path(name).unwrap(),
                FieldValue::Unsigned32(value),
                false,
            );
        }
        let readers = Readers::get(&entity);
        assert_eq!(readers.first(), Some(6));
        assert_eq!(readers.hp(2), Some(42));
        assert_eq!(readers.hp(1), None);
        assert_eq!(readers.missing(), None);
    }

    #[test]
    fn indexed_fields_read_arrays_and_follow_vector_shrinks() {
        use crate::{Class, Entity, FieldValue};

        let serializer = schema();
        let class = Rc::new(Class::new(1, "Team".into(), serializer.clone()));
        crate::fields! {
            Readers {
                hp[player]: u32 = "players.*.hp",
                item[slot]: u32 = "items.*",
                invalid[slot]: u32 = "items.*.hp",
            }
        }
        let mut entity = Entity::new(1, 1, class, Default::default());
        for (name, value) in [
            ("players.0000.hp", 90),
            ("players.0001.hp", 42),
            ("items.0002", 7),
        ] {
            let path = serializer.get_path(name).unwrap();
            entity
                .state
                .set(&path, FieldValue::Unsigned32(value), false);
        }
        let readers = Readers::get(&entity);
        assert_eq!(readers.item(2), Some(7));
        assert_eq!(readers.invalid(2), None);
        assert_eq!(readers.hp(1), Some(42));
        assert_eq!(readers.hp(65536), None);
        drop(readers);
        let length = serializer.get_path("players").unwrap();
        entity.state.set(&length, FieldValue::Unsigned32(1), true);
        let readers = Readers::get(&entity);
        assert_eq!(readers.hp(1), None);
        assert_eq!(readers.hp(0), Some(90));
    }

    #[test]
    fn bound_readers_share_class_paths_and_follow_indices() {
        use crate::{Class, Entity, FieldValue};

        crate::fields! {
            Stats {
                hp[player]: u32 = "players.*.hp",
                item: u32 = "items.0001",
            }
        }
        let serializer = schema();
        let class = Rc::new(Class::new(1, "Team".into(), serializer.clone()));
        let first_paths = class.cached_field_set::<Stats>();
        let second_paths = class.cached_field_set::<Stats>();
        assert!(Rc::ptr_eq(&first_paths, &second_paths));
        let copied = (*class).clone();
        assert!(!Rc::ptr_eq(
            &first_paths,
            &copied.cached_field_set::<Stats>()
        ));
        assert!(Rc::ptr_eq(&first_paths, &class.cached_field_set::<Stats>()));
        let reused = Class::new(1, "Team".into(), serializer.clone());
        assert!(!Rc::ptr_eq(
            &first_paths,
            &reused.cached_field_set::<Stats>()
        ));
        crate::fields! { Marks { item: u32 = "items.0001" } }
        let marks = class.cached_field_set::<Marks>();
        assert!(Rc::ptr_eq(&marks, &class.cached_field_set::<Marks>()));
        assert!(Rc::ptr_eq(&first_paths, &class.cached_field_set::<Stats>()));
        let other_class = Class::new(20, "Other".into(), serializer.clone());
        let other_paths = other_class.cached_field_set::<Stats>();
        assert!(Rc::ptr_eq(
            &other_paths,
            &other_class.cached_field_set::<Stats>()
        ));
        assert!(Rc::ptr_eq(&first_paths, &class.cached_field_set::<Stats>()));

        let hp = serializer.get_path("players.0001.hp").unwrap();
        let item = serializer.get_path("items.0001").unwrap();
        let mut entity = Entity::new(0, 1, class.clone(), Default::default());
        entity.state.set(&hp, FieldValue::Unsigned32(42), false);
        entity.state.set(&item, FieldValue::Unsigned32(7), false);

        let fields = Stats::get(&entity);
        assert_eq!(fields.hp(1), Some(42));
        assert_eq!(fields.hp(0), None);
        assert_eq!(fields.item(), Some(7));

        let other = Entity::new(1, 1, class, Default::default());
        let left = Stats::get(&entity);
        let right = Stats::get(&other);
        assert!(Rc::ptr_eq(&left.fields, &right.fields));
        assert_eq!(right.hp(1), None);

        let old = Rc::clone(&left.fields);
        drop((left, right));
        entity.class = Rc::new(Class::new(1, "Team".into(), schema()));
        assert_eq!(
            old.hp
                .as_ref()
                .and_then(|field| field.read::<u32>(&entity, [1])),
            None
        );
        assert_eq!(
            old.item
                .as_ref()
                .and_then(|field| field.read::<u32>(&entity, [])),
            None
        );
    }

    #[test]
    fn disabling_a_pointer_detaches_its_children_from_the_baseline() {
        use crate::entity::field::FieldState;
        use crate::FieldValue::{Boolean, Unsigned32};
        let mut body = Serializer::default();
        body.fields.push(field("x", FieldModel::Value));
        let mut schema = Serializer::default();
        let mut pointer = field("body", FieldModel::Pointer(body.into()));
        Rc::get_mut(&mut pointer).unwrap().decoder = FieldDecoder::Boolean;
        schema.fields.push(pointer);
        let parent = schema.get_path("body").unwrap();
        let x = schema.get_path("body.x").unwrap();
        let container = schema.get_decoder(&parent).1;
        let mut baseline = FieldState::default();
        baseline.set(&parent, Boolean(true), container);
        baseline.set(&x, Unsigned32(77), false);
        for batched in [true, false] {
            let mut state = baseline.clone();
            if batched {
                state.set_fields_with(
                    &[parent],
                    |_| (Boolean(false), container),
                    |_, old, new| {
                        assert_eq!(*old, Some(Boolean(true)));
                        assert_eq!(new, &Boolean(false));
                    },
                );
            } else {
                state.set(&parent, Boolean(false), container);
            }
            assert_eq!(state.get_value(&parent), Some(&Boolean(false)));
            assert_eq!(state.get_value(&x), None);
            state.set(&parent, Boolean(true), container);
            assert_eq!(state.get_value(&x), None);
            state.set(&x, Unsigned32(22), false);
            assert_eq!(state.get_value(&x), Some(&Unsigned32(22)));
            assert_eq!(baseline.get_value(&x), Some(&Unsigned32(77)));
        }
    }

    #[test]
    fn declared_fields_follow_values_and_reject_other_classes_and_replays() {
        use crate::{Class, Entity, FieldValue};

        let serializer = schema();
        let class = Rc::new(Class::new(1, "Team".into(), serializer.clone()));
        crate::fields! {
            Readers {
                hp: u32 = "players.0001.hp",
                wrong_type: String = "players.0001.hp",
            }
        }
        let path = serializer.get_path("players.0001.hp").unwrap();
        let mut entity = Entity::new(1, 1, class.clone(), Default::default());
        assert_eq!(Readers::get(&entity).hp(), None);
        for value in [100, 42] {
            entity
                .state
                .set(&path, FieldValue::Unsigned32(value), false);
            assert_eq!(Readers::get(&entity).hp(), Some(value));
            assert_eq!(Readers::get(&entity).wrong_type(), None);
        }
        let held = Rc::clone(&Readers::get(&entity).fields);
        let other = Entity::new(2, 1, class, entity.state.clone());
        assert_eq!(Readers::get(&other).hp(), Some(42));
        entity.class = Rc::new(Class::new(2, "Other".into(), serializer));
        assert_eq!(
            held.hp
                .as_ref()
                .and_then(|field| field.read::<u32>(&entity, [])),
            None
        );
        entity.class = Rc::new(Class::new(1, "Team".into(), schema()));
        assert_eq!(
            held.hp
                .as_ref()
                .and_then(|field| field.read::<u32>(&entity, [])),
            None
        );
    }

    #[test]
    fn compiled_fields_match_qualified_names_and_short_aliases() {
        crate::fields! {
            Readers {
                qualified: u32 = "body.node.位置",
                short: u32 = "位置",
                missing: u32 = "body.node.位置Extra",
            }
        }

        let mut schema = Serializer::default();
        let mut value = field("位置", FieldModel::Value);
        Rc::get_mut(&mut value).unwrap().send_node = Some("body.node".into());
        schema.fields.push(value);
        let path = schema.get_path("body.node.位置").unwrap();
        let class = crate::Class::new(1, "Test".into(), schema.into());
        let mut entity = crate::Entity::new(1, 1, class.into(), Default::default());
        entity
            .state
            .set(&path, crate::FieldValue::Unsigned32(42), false);
        let fields = Readers::get(&entity);
        assert_eq!(fields.qualified(), Some(42));
        assert_eq!(fields.short(), Some(42));
        assert_eq!(fields.missing(), None);
    }

    #[test]
    fn descriptors_match_declared_spelling_and_one_numeric_component() {
        crate::fields! {
            Spell {
                health: i32 = "m_iHealth",
                items[index]: usize = "m_hItems.*",
            }
        }
        assert!(Spell::health.matches("m_iHealth"));
        assert!(!Spell::health.matches("m_iHealthExtra"));
        assert!(!Spell::health.matches("m_iHealth.extra"));
        assert!(Spell::items.matches("m_hItems.0002"));
        assert!(Spell::items.matches("m_hItems.7"));
        assert!(!Spell::items.matches("m_hItems"));
        assert!(!Spell::items.matches("m_hItems.x"));
        assert!(!Spell::items.matches("m_hItems.0002.owner"));
    }

    #[test]
    fn descriptors_resolve_short_names_send_nodes_pointers_and_wildcards() {
        crate::fields! {
            Mark {
                value: u32 = "x",
                qualified: u32 = "node.x",
                health[player]: u32 = "players.*.body.hp",
                missing: u32 = "nope",
            }
        }
        let mut body = Serializer::default();
        body.fields.push(field("hp", FieldModel::Value));
        body.fields.push(field("mana", FieldModel::Value));
        let mut player = Serializer::default();
        player
            .fields
            .push(field("body", FieldModel::Pointer(body.into())));
        let mut schema = Serializer::default();
        let mut marked = field("x", FieldModel::Value);
        Rc::get_mut(&mut marked).unwrap().send_node = Some("node".into());
        schema.fields.push(marked);
        schema
            .fields
            .push(field("players", FieldModel::Vector(player.into())));
        let class = crate::Class::new(1, "CTest".into(), schema.into());
        let short = class.serializer.get_path("x").unwrap();
        let qualified = class.serializer.get_path("node.x").unwrap();
        assert_eq!(short, qualified);
        assert_eq!(class.serializer.get_name(&short).as_ref(), "node.x");
        assert!(Mark::value.matches_path(&class, &short));
        assert!(Mark::qualified.matches_path(&class, &qualified));
        assert!(Mark::value.matches_components(&class, short.as_slice()));
        assert!(!Mark::value.matches("node.x"));
        assert!(Mark::qualified.matches("node.x"));
        assert!(!Mark::missing.matches_path(&class, &short));
        assert!(!Mark::value.matches_components(&class, &[]));

        let health = class.serializer.get_path("players.0004.body.hp").unwrap();
        let mana = class.serializer.get_path("players.0004.body.mana").unwrap();
        assert!(Mark::health.matches_path(&class, &health));
        assert!(!Mark::health.matches_path(&class, &mana));
        assert!(Mark::value.matches_path(&class, &short));
    }

    #[test]
    fn property_lookup_keeps_the_canonical_field_name() {
        let mut serializer = Serializer::default();
        serializer.fields.push(Rc::new(SerializerField {
            var_name: "x".into(),
            send_node: Some(Rc::from("node")),
            field_type: Rc::new(FieldType::new("uint32")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));

        let path = serializer.get_path("node.x").unwrap();
        assert_eq!(serializer.get_name(&path).as_ref(), "node.x");
        assert_eq!(serializer.get_path("x").unwrap(), path);
        assert_eq!(serializer.get_name(&path).as_ref(), "node.x");

        let mut alias_first = Serializer::default();
        alias_first.fields.push(Rc::new(SerializerField {
            var_name: "x".into(),
            send_node: Some(Rc::from("node")),
            field_type: Rc::new(FieldType::new("uint32")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
        let path = alias_first.get_path("x").unwrap();
        assert_eq!(alias_first.get_name(&path).as_ref(), "node.x");
    }
}

#[cfg(feature = "entity-field-updates")]
mod field_capture {
    use crate::entity::field::SerializerField;
    use crate::entity::field::*;
    use crate::prelude::*;
    use crate::proto::CDemoFileInfo;
    use crate::proto::Message;
    use crate::stream::reader::SliceReader;
    use crate::writer::write_demo_message;
    use crate::Class;

    struct Capture(bool, usize);
    impl Observer for Capture {
        fn interests(&self) -> Interests {
            Interests::ENTITY_STATE | Interests::ENTITY_FIELD_UPDATES
        }
        fn should_capture_entity_fields(&self, _: &Entity) -> bool {
            self.0
        }
        fn on_entity_field_updates(
            &mut self,
            _: &crate::Context,
            _: &Entity,
            updates: &[EntityFieldUpdate],
        ) -> ObserverResult {
            self.1 += updates.len();
            Ok(())
        }
    }

    fn test_parser(replay: &mut Vec<u8>) -> Parser<'_, SliceReader<'_>> {
        replay.extend_from_slice(b"PBDEMS2\0\x10\0\0\0\0\0\0\0");
        write_demo_message(
            &mut *replay,
            EDemoCommands::DemFileInfo,
            0,
            &CDemoFileInfo::default().encode_to_vec(),
        )
        .unwrap();
        let mut parser = Parser::from_slice(replay).unwrap();
        let mut serializer = Serializer::default();
        serializer.fields.push(std::rc::Rc::new(SerializerField {
            var_name: "m_bTest".into(),
            send_node: None,
            field_type: std::rc::Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
        parser.context.entities.entities_vec[0].class =
            std::rc::Rc::new(Class::new(0, "CTest".into(), serializer.into()));
        parser
    }

    #[test]
    fn capture_can_use_context_and_event_before_decoding() {
        struct Gate(usize);
        #[observer]
        impl Gate {
            #[should_capture_entity_fields]
            fn capture(&self, event: EntityEvents, entity: &Entity, ctx: &Context) -> bool {
                matches!(event, EntityEvents::Updated)
                    && ctx.tick() == 42
                    && entity.class().name() == "CTest"
            }
            #[on_field_update]
            fn write(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
                self.0 += 1;
                Ok(())
            }
        }
        let mut replay = Vec::new();
        let mut parser = test_parser(&mut replay);
        let observer = parser.add_observer(Gate(0));
        for (tick, event) in [
            (41, EntityEvents::Updated),
            (42, EntityEvents::Created),
            (42, EntityEvents::Updated),
        ] {
            parser.context.tick = tick;
            parser
                .read_entity_fields(&mut SliceReader::new(&[0b1010]), 0, None, event)
                .unwrap();
        }
        assert_eq!(observer.borrow().0, 1);
    }

    #[test]
    fn reused_field_updates_only_deliver_the_current_batch() {
        struct Batches(usize);
        impl Observer for Batches {
            fn interests(&self) -> Interests {
                Interests::ENTITY_STATE | Interests::ENTITY_FIELD_UPDATES
            }

            fn on_entity_field_updates(
                &mut self,
                _: &crate::Context,
                _: &Entity,
                updates: &[EntityFieldUpdate],
            ) -> ObserverResult {
                if self.0 == 1 {
                    assert!(updates.is_empty());
                } else {
                    assert_eq!(updates.len(), 1);
                    let update = &updates[0];
                    assert_eq!(update.path, [0]);
                    assert_eq!(update.name, "m_bTest");
                    assert_eq!(update.field_type, "bool");
                    assert_eq!(
                        update.before,
                        (self.0 == 2).then_some(FieldValue::Boolean(true))
                    );
                    assert_eq!(update.after, FieldValue::Boolean(self.0 == 0));
                }
                self.0 += 1;
                Ok(())
            }
        }

        let mut replay = Vec::new();
        let mut parser = test_parser(&mut replay);
        let observer = parser.add_observer(Batches(0));
        for bytes in [[0b1010], [0b0001], [0b0010]] {
            parser
                .read_entity_fields(
                    &mut SliceReader::new(&bytes),
                    0,
                    None,
                    crate::EntityEvents::Updated,
                )
                .unwrap();
        }
        assert_eq!(observer.borrow().0, 3);
    }

    #[test]
    fn excluded_capture_still_decodes_and_other_observers_can_capture() {
        let mut replay = Vec::new();
        let mut parser = test_parser(&mut replay);
        let excluded = parser.add_observer(Capture(false, 0));
        let bytes = [0b1010];
        parser
            .read_entity_fields(
                &mut SliceReader::new(&bytes),
                0,
                None,
                crate::EntityEvents::Updated,
            )
            .unwrap();
        assert_eq!(
            parser.context.entities.entities_vec[0]
                .get_property("m_bTest")
                .unwrap(),
            &FieldValue::Boolean(true)
        );
        assert_eq!(excluded.borrow().1, 0);
        assert!(parser.field_recipients.is_empty());

        let included = parser.add_observer(Capture(true, 0));
        parser
            .read_entity_fields(
                &mut SliceReader::new(&bytes),
                0,
                None,
                crate::EntityEvents::Updated,
            )
            .unwrap();
        assert_eq!(excluded.borrow().1, 0);
        assert_eq!(included.borrow().1, 1);
    }

    #[test]
    fn filters_use_pre_write_state_even_when_another_observer_captures() {
        struct Before(std::cell::Cell<usize>, usize);
        #[crate::observer]
        impl Before {
            #[crate::should_capture_entity_fields]
            fn accept(&self, entity: &Entity) -> bool {
                self.0.set(self.0.get() + 1);
                matches!(
                    entity.get_property("m_bTest"),
                    Ok(FieldValue::Boolean(true))
                )
            }

            #[crate::on_field_update(class = "CTest")]
            fn batch(&mut self, updates: &[EntityFieldUpdate]) -> ObserverResult {
                self.1 += updates.len();
                Ok(())
            }
        }
        let mut replay = Vec::new();
        let mut parser = test_parser(&mut replay);
        let before = parser.add_observer(Before(Default::default(), 0));
        let all = parser.add_observer(Capture(true, 0));
        parser
            .read_entity_fields(
                &mut SliceReader::new(&[0b1010]),
                0,
                None,
                crate::EntityEvents::Updated,
            )
            .unwrap();
        assert_eq!(before.borrow().1, 0);
        parser
            .read_entity_fields(
                &mut SliceReader::new(&[0b0010]),
                0,
                None,
                crate::EntityEvents::Updated,
            )
            .unwrap();
        assert_eq!(before.borrow().0.get(), 2);
        assert_eq!(before.borrow().1, 1);
        assert_eq!(all.borrow().1, 2);
    }

    #[test]
    fn rejected_fields_still_update_state_and_other_handlers_can_request_them() {
        struct Selected(usize);
        #[crate::observer]
        impl Selected {
            #[crate::on_field_update(class = starts_with("CT"), field = not("m_bTest"))]
            fn other(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
                panic!("wrong field delivered")
            }

            #[crate::on_field_update(class = "COther", field = "m_bTest")]
            fn other_class(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
                panic!("wrong class delivered")
            }

            #[crate::on_field_update(class = "CTest", field = "m_missing")]
            fn missing(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
                self.0 += 1;
                Ok(())
            }
        }
        let mut replay = Vec::new();
        let mut parser = test_parser(&mut replay);
        let selected = parser.add_observer(Selected(0));
        assert!(!selected.should_capture_entity_fields(&Entity::default()));
        assert!(selected.should_capture_entity_fields(&parser.context.entities.entities_vec[0]));
        let matches = selected.field_capture_filter().unwrap();
        assert!(!matches("CTest", "m_bTest"));
        assert!(matches("COther", "m_bTest"));
        assert!(matches("CTest", "m_missing"));
        parser
            .read_entity_fields(
                &mut SliceReader::new(&[0b1010]),
                0,
                None,
                crate::EntityEvents::Updated,
            )
            .unwrap();
        assert_eq!(
            parser.context.entities.entities_vec[0]
                .get_property("m_bTest")
                .unwrap(),
            &FieldValue::Boolean(true)
        );
        struct Matching(usize);
        #[crate::observer]
        impl Matching {
            #[crate::on_field_update(field = any("m_bTest", ends_with("Health")))]
            fn matched(&mut self, write: &EntityFieldUpdate) -> ObserverResult {
                assert_eq!(write.before, Some(FieldValue::Boolean(true)));
                assert_eq!(write.after, FieldValue::Boolean(false));
                self.0 += 1;
                Ok(())
            }
        }
        let matching = parser.add_observer(Matching(0));
        parser
            .read_entity_fields(
                &mut SliceReader::new(&[0b0010]),
                0,
                None,
                crate::EntityEvents::Updated,
            )
            .unwrap();
        assert_eq!(matching.borrow().0, 1);
        assert_eq!(selected.borrow().0, 0);
    }

    #[test]
    fn descriptors_capture_the_field_a_reader_resolves() {
        crate::fields! {
            Mark { value: bool = "x" }
        }
        struct Seen(usize);
        #[observer]
        impl Seen {
            #[on_field_update(field = Mark::value)]
            fn changed(&mut self, update: &EntityFieldUpdate) -> ObserverResult {
                assert_eq!(update.name, "node.x");
                assert_eq!(update.after, FieldValue::Boolean(true));
                self.0 += 1;
                Ok(())
            }
        }
        struct Mixed(Vec<String>);
        #[observer]
        impl Mixed {
            #[on_field_update(field = any(Mark::value, ends_with("mana")))]
            fn changed(&mut self, update: &EntityFieldUpdate) -> ObserverResult {
                self.0.push(update.name.clone());
                Ok(())
            }
        }

        let mut replay = Vec::new();
        let mut parser = test_parser(&mut replay);
        let mut serializer = Serializer::default();
        serializer.fields.push(std::rc::Rc::new(SerializerField {
            var_name: "x".into(),
            send_node: Some("node".into()),
            field_type: std::rc::Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
        serializer.fields.push(std::rc::Rc::new(SerializerField {
            var_name: "mana".into(),
            send_node: None,
            field_type: std::rc::Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
        let class = std::rc::Rc::new(Class::new(0, "CTest".into(), serializer.into()));
        parser.context.entities.entities_vec[0].class = class.clone();

        let seen = parser.add_observer(Seen(0));
        assert!(seen.field_capture_filter().is_none());
        let paths = seen.field_path_filter().unwrap();
        let value = class.serializer.get_path("x").unwrap();
        let mana = class.serializer.get_path("mana").unwrap();
        assert!(paths(&class, &value));
        assert!(!paths(&class, &mana));
        parser
            .read_entity_fields(
                &mut SliceReader::new(&[0b1010]),
                0,
                None,
                crate::EntityEvents::Updated,
            )
            .unwrap();
        assert_eq!(seen.borrow().0, 1);

        let mixed = parser.add_observer(Mixed(Vec::new()));
        assert!(mixed.field_capture_filter().is_none());
        let paths = mixed.field_path_filter().unwrap();
        assert!(paths(&class, &value));
        assert!(paths(&class, &mana));
    }
}

mod field_rewrite {
    use crate::entity::field::Serializer;
    use crate::entity::field::{FieldDecoder, FieldModel, FieldType, FieldValue, SerializerField};
    use crate::prelude::*;
    use crate::proto::CDemoFileInfo;
    use crate::proto::Message;
    use crate::stream::reader::SliceReader;
    use crate::writer::DemoWriter;
    use crate::writer::{write_demo_message, DemoRewriter};
    use crate::Class;
    use std::io::Cursor;
    use std::rc::Rc;

    const INPUT: u8 = 0b1010_1000;
    const EDITED: u8 = INPUT | (1 << 6);

    fn test_class(fields: [&str; 3]) -> Rc<Class> {
        let mut serializer = Serializer::default();
        for name in fields {
            serializer.fields.push(Rc::new(SerializerField {
                var_name: name.into(),
                send_node: None,
                field_type: Rc::new(FieldType::new("bool")),
                model: FieldModel::Value,
                decoder: FieldDecoder::Boolean,
            }));
        }
        Rc::new(Class::new(0, "CTest".into(), serializer.into()))
    }

    fn empty_writer(replay: &mut Vec<u8>) -> DemoWriter<'_, SliceReader<'_>, Cursor<Vec<u8>>> {
        replay.extend_from_slice(b"PBDEMS2\0\x10\0\0\0\0\0\0\0");
        write_demo_message(
            &mut *replay,
            EDemoCommands::DemFileInfo,
            0,
            &CDemoFileInfo::default().encode_to_vec(),
        )
        .unwrap();
        DemoWriter::from_slice(replay, Cursor::new(Vec::new())).unwrap()
    }

    fn fixture(replay: &mut Vec<u8>) -> DemoWriter<'_, SliceReader<'_>, Cursor<Vec<u8>>> {
        let mut writer = empty_writer(replay);
        let class = test_class(["first", "target", "last"]);
        writer
            .parser
            .context
            .classes
            .classes_vec
            .push(class.clone());
        writer.parser.context.entities.entities_vec[0] =
            Entity::new(0, 1, class, Default::default());
        writer
    }

    struct Edit(bool);
    #[rewriter]
    impl Edit {
        #[should_track_entity]
        fn track(&mut self) -> bool {
            self.0
        }

        #[rewrite_field(class = starts_with("CT"), field = any("target", "absent"))]
        fn edit(&mut self, entity: &Entity, value: bool) -> bool {
            if self.0 {
                assert_eq!(
                    entity.get_property("last").unwrap(),
                    &FieldValue::Boolean(true)
                );
            }
            !value
        }
    }

    #[test]
    fn rewrites_serialized_lengths_only_for_resized_entities() {
        use crate::proto::CSvcMsgPacketEntities;
        use crate::stream::writer::{BitsWriter, BitstreamWriter};

        struct Resize;
        #[rewriter]
        impl Resize {
            #[rewrite_field(class = "CTest", field = any("first", "target", "last"))]
            fn resize(&mut self, value: &str) -> String {
                match value {
                    "" => "12345".into(),
                    "12345" => String::new(),
                    _ => "b".into(),
                }
            }
        }

        fn payload(values: [&str; 4]) -> Vec<u8> {
            let mut bytes = Vec::new();
            let mut bits = BitstreamWriter::new(&mut bytes);
            for (i, value) in values.into_iter().enumerate() {
                if i == 1 {
                    bits.write_bits(8, 3 << 6).unwrap(); // delete
                    bits.write_bits(8, 2 << 6).unwrap(); // create
                    bits.write_bits(1, 1).unwrap();
                    bits.write_bits(17, 1).unwrap();
                    bits.write_var_u32(0).unwrap();
                } else {
                    bits.write_bits(8, 0).unwrap();
                }
                bits.write_bits(5, 8).unwrap();
                for _ in 0..3 {
                    bits.write_cstring(value).unwrap();
                }
            }
            bits.flush().unwrap();
            drop(bits);
            bytes
        }

        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        let mut serializer = Serializer::default();
        for name in ["first", "target", "last"] {
            serializer.fields.push(Rc::new(SerializerField {
                var_name: name.into(),
                send_node: None,
                field_type: Rc::new(FieldType::new("CUtlString")),
                model: FieldModel::Value,
                decoder: FieldDecoder::String,
            }));
        }
        let class = Rc::new(Class::new(1, "CTest".into(), serializer.into()));
        writer.parser.context.classes.class_id_size = 1;
        writer
            .parser
            .context
            .classes
            .classes_vec
            .push(class.clone());
        let entities = &mut writer.parser.context.entities.entities_vec;
        for (index, entity) in entities[..5].iter_mut().enumerate() {
            *entity = Entity::new(index as u32, 1, class.clone(), Default::default());
        }
        writer.add_rewriter(Resize);
        let packet = CSvcMsgPacketEntities {
            updated_entries: Some(5),
            entity_data: Some(payload(["a", "", "12345", "a"])),
            serialized_entities: Some(vec![53, 29, 0x95, 1, 53]),
            ..Default::default()
        };
        let bytes = writer
            .rewrite_svc_packet_entities(&packet.encode_to_vec())
            .unwrap()
            .unwrap();
        let result = CSvcMsgPacketEntities::decode(bytes.as_slice()).unwrap();
        assert_eq!(result.serialized_entities(), &[53, 0x95, 1, 29, 53]);
        assert_eq!(result.entity_data(), payload(["b", "12345", "", "b"]));

        for serialized_entities in [None, Some(Vec::new())] {
            let input = CSvcMsgPacketEntities {
                serialized_entities,
                ..packet.clone()
            };
            let bytes = writer
                .rewrite_svc_packet_entities(&input.encode_to_vec())
                .unwrap()
                .unwrap();
            let rewritten = CSvcMsgPacketEntities::decode(bytes.as_slice()).unwrap();
            assert_eq!(rewritten.serialized_entities, input.serialized_entities);
            assert_eq!(rewritten.entity_data, result.entity_data);
        }
    }

    struct Other;
    #[rewriter]
    impl Other {
        #[rewrite_field(class = "COther")]
        fn unused(&mut self, _: &FieldValue) -> Option<FieldValue> {
            unreachable!()
        }
    }

    #[test]
    fn missing_field_lookups_are_local_to_each_serializer() {
        let a = test_class(["first", "target", "last"]);
        let b = test_class(["other", "target", "last"]);
        for name in ["other", "other", "missing", "other"] {
            assert!(matches!(
                a.serializer.get_path(name),
                Err(crate::error::SerializerError::NoFieldPath(missing)) if missing == name
            ));
            assert_eq!(a.serializer.get_path("first").unwrap().as_slice(), &[0]);
        }
        assert_eq!(b.serializer.get_path("other").unwrap().as_slice(), &[0]);
    }

    #[test]
    fn many_missing_properties_do_not_displace_valid_paths() {
        let class = test_class(["first", "target", "last"]);
        let serializer = &class.serializer;
        assert_eq!(serializer.get_path("first").unwrap().as_slice(), &[0]);
        for i in 0..128 {
            let name = format!("unknown.{i:04}");
            assert!(matches!(
                serializer.get_path(&name),
                Err(crate::error::SerializerError::NoFieldPath(missing)) if missing == name
            ));
        }
        for name in ["unknown.0000", "unknown.0127"] {
            assert!(serializer.get_path(name).is_err());
            assert_eq!(serializer.get_path("first").unwrap().as_slice(), &[0]);
            assert_eq!(serializer.get_path("last").unwrap().as_slice(), &[2]);
        }
    }

    #[test]
    fn property_macros_borrow_static_names_and_format_dynamic_names_once() -> ObserverResult {
        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(Edit(true));
        writer.rewrite_entity_data(&[0, INPUT], 1, None)?;
        let entity = &writer.parser.context.entities.entities_vec[0];
        assert!(matches!(
            property!(@name "last"),
            std::borrow::Cow::Borrowed("last")
        ));
        assert!(property!(entity, bool, "last"));
        let name = "last";
        let value: bool = property!(entity, "{name}");
        assert!(value);
        let mut calls = 0;
        let formatted: Option<bool> = try_property!(entity, "{}", {
            calls += 1;
            name
        });
        assert_eq!(formatted, Some(true));
        assert_eq!(calls, 1);
        assert_eq!(try_property!(entity, bool, "missing"), None);
        Ok(())
    }

    #[test]
    fn filters_are_additive_and_preserve_unmatched_baseline_bits() {
        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(Other);
        assert!(!writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().1);
        writer.add_rewriter(Edit(true));
        assert!(!writer.matches_field("CTest", Some("first")));
        assert!(writer.matches_field("COther", Some("first")));
        assert_eq!(
            writer
                .rewrite_instance_baseline_data(0, &[INPUT, 0x5a])
                .unwrap(),
            Some(vec![EDITED, 0x5a])
        );
    }

    #[test]
    fn reused_class_ids_do_not_inherit_field_filter_decisions() {
        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(Edit(true));
        assert_eq!(
            writer.rewrite_instance_baseline_data(0, &[INPUT]).unwrap(),
            Some(vec![EDITED])
        );

        // The same class ID now has the target at path 0 instead of path 1.
        writer.parser.context.classes.classes_vec[0] = test_class(["target", "first", "last"]);
        assert_eq!(
            writer.rewrite_instance_baseline_data(0, &[INPUT]).unwrap(),
            Some(vec![INPUT ^ (1 << 5)])
        );
    }

    #[test]
    fn new_rewriters_can_match_previously_rejected_fields() {
        struct First;
        #[rewriter]
        impl First {
            #[rewrite_field(field = "first")]
            fn flip(&mut self, value: bool) -> bool {
                !value
            }
        }

        for track in [true, false] {
            let mut replay = Vec::new();
            let mut writer = fixture(&mut replay);
            writer.add_rewriter(Edit(track));
            assert_eq!(
                writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
                [0, EDITED]
            );
            writer.add_rewriter(First);
            // The first value follows three PlusOne codes and Finish.
            assert_eq!(
                writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
                [0, EDITED ^ (1 << 5)]
            );
        }
    }

    #[test]
    fn baseline_and_packet_rewrites_do_not_reuse_stale_fields() {
        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(Edit(true));

        let first_only = 0b1010;
        for _ in 0..2 {
            assert_eq!(
                writer.rewrite_instance_baseline_data(0, &[INPUT]).unwrap(),
                Some(vec![EDITED])
            );
            assert!(
                !writer
                    .rewrite_entity_data(&[0, first_only], 1, None)
                    .unwrap()
                    .1
            );
            assert_eq!(
                writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
                [0, EDITED]
            );
            assert_eq!(
                writer
                    .rewrite_instance_baseline_data(0, &[first_only])
                    .unwrap(),
                None
            );
        }
    }

    #[test]
    fn edited_packet_preserves_neighbors_with_and_without_tracking() {
        for track in [true, false] {
            let mut replay = Vec::new();
            let mut writer = fixture(&mut replay);
            writer.add_rewriter(Edit(track));
            let (bytes, changed) = writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap();
            assert!(changed);
            assert_eq!(bytes, [0, EDITED]);
            let entity = &writer.parser.context.entities.entities_vec[0];
            assert_eq!(entity.get_property("last").is_ok(), track);
        }
    }

    #[test]
    fn rewriters_can_decline_replacements_and_share_tracking() {
        struct Local(bool, bool);
        #[rewriter]
        impl Local {
            #[should_track_entity]
            fn track(&self) -> bool {
                self.1
            }
            #[rewrite_field(field = "first")]
            fn flip(&self, value: bool) -> Option<bool> {
                self.0.then_some(!value)
            }
        }
        for local_first in [true, false] {
            let mut replay = Vec::new();
            let mut writer = fixture(&mut replay);
            if !local_first {
                writer.add_rewriter(Edit(false));
            }
            let local = writer.add_rewriter(Local(false, true));
            if local_first {
                writer.add_rewriter(Edit(false));
            }
            assert_eq!(
                writer.rewrite_instance_baseline_data(0, &[INPUT]).unwrap(),
                Some(vec![EDITED])
            );
            assert_eq!(
                writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
                [0, EDITED]
            );
            assert!(writer.parser.context.entities.entities_vec[0]
                .get_property("last")
                .is_ok());
            *local.borrow_mut() = Local(true, false);
            assert_eq!(
                writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
                [0, EDITED ^ (1 << 5)]
            );
            assert!(writer.parser.context.entities.entities_vec[0]
                .get_property("last")
                .is_err());
        }
    }

    #[test]
    fn field_only_filters_apply_across_classes() {
        struct FieldOnly;
        #[rewriter]
        impl FieldOnly {
            #[rewrite_field(field = all(starts_with("tar"), not(ends_with("x"))))]
            fn flip(&mut self, value: bool) -> bool {
                !value
            }
        }

        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(FieldOnly);
        assert!(writer.matches_field("OtherClass", Some("target")));
        assert!(!writer.matches_field("CTest", Some("last")));
        assert_eq!(
            writer.rewrite_instance_baseline_data(0, &[INPUT]).unwrap(),
            Some(vec![EDITED])
        );
        assert_eq!(
            writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
            [0, EDITED]
        );
    }

    #[cfg(feature = "entity-field-selection")]
    #[test]
    fn writer_selects_callback_and_read_paths_in_baselines_and_updates() {
        crate::fields! { Reads { flag: bool = "last" } }
        crate::fields! { Edits { target: bool = "target" } }
        struct Select;
        #[rewriter]
        #[track_fields(class = "CTest", fields = [Reads])]
        impl Select {
            #[rewrite_field(class = "CTest", field = Edits::target)]
            fn flip(&mut self, entity: &Entity, value: bool) -> bool {
                assert_eq!(Reads::get(entity).flag(), Some(true));
                assert_eq!(Edits::get(entity).target(), Some(value));
                assert!(entity.get_property("first").is_err());
                !value
            }
        }

        let mut replay = Vec::new();
        let mut writer = empty_writer(&mut replay);
        writer.add_rewriter(Select);
        super::load_selection_classes(&mut writer.parser);
        let class = writer.parser.context.classes.classes_vec[0].clone();
        writer.parser.context.entities.entities_vec[0] =
            Entity::new(0, 1, class.clone(), Default::default());
        writer
            .parser
            .context
            .baselines
            .baselines
            .insert(0, vec![INPUT].into());
        let baseline = writer.parser.entity_baseline_state(&class);
        assert!(baseline
            .get_value(&class.serializer.get_path("first").unwrap())
            .is_none());
        assert_eq!(
            baseline.get_value(&class.serializer.get_path("last").unwrap()),
            Some(&FieldValue::Boolean(true))
        );
        assert_eq!(
            writer.rewrite_instance_baseline_data(0, &[INPUT]).unwrap(),
            Some(vec![EDITED])
        );
        assert_eq!(
            writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
            [0, EDITED]
        );
        let entity = &writer.parser.context.entities.entities_vec[0];
        assert_eq!(Edits::get(entity).target(), Some(true));
        assert!(entity.get_property("first").is_err());
    }

    #[cfg(feature = "entity-field-selection")]
    #[test]
    fn selective_writer_preserves_unmatched_updates_across_deletes() {
        crate::fields! { Reads { flag: bool = "first" } }
        struct Flip;
        #[rewriter]
        #[track_fields(class = "CTest", fields = Reads)]
        impl Flip {
            #[rewrite_field(class = "CTest", field = "target")]
            fn flip(&mut self, value: bool) -> bool {
                !value
            }
        }

        for indexed in [false, true] {
            let mut replay = Vec::new();
            let mut writer = empty_writer(&mut replay);
            writer.add_rewriter(Flip);
            super::load_selection_classes(&mut writer.parser);
            let ctx = &mut writer.parser.context;
            for (index, class) in [(0, 1), (2, 0)] {
                ctx.entities.entities_vec[index] = Entity::new(
                    index as u32,
                    1,
                    ctx.classes.classes_vec[class].clone(),
                    Default::default(),
                );
            }
            let mut lengths = indexed.then(|| vec![8, 8]);
            let input = [0, INPUT, 3 << 6, 0, INPUT];
            let (out, changed) = writer
                .rewrite_entity_data(&input, 3, lengths.as_mut())
                .unwrap();
            assert!(changed);
            assert_eq!(out, [0, INPUT, 3 << 6, 0, EDITED]);
            assert_eq!(lengths, indexed.then(|| vec![8, 8]));
            let entities = &writer.parser.context.entities.entities_vec;
            assert_eq!(Reads::get(&entities[0]).flag(), None);
            assert_eq!(Reads::get(&entities[2]).flag(), Some(true));
            assert!(entities[2].get_property("last").is_err());
        }
    }

    #[cfg(feature = "entity-field-selection")]
    #[test]
    fn writer_unions_tracking_only_sets_and_defaults_to_full_state() {
        crate::fields! { FirstFields { flag: bool = "first" } }
        crate::fields! { LastFields { flag: bool = "last" } }
        struct First;
        #[rewriter]
        #[track_fields(FirstFields)]
        impl First {}
        struct Last;
        #[rewriter]
        #[track_fields(class = "CTest", fields = LastFields)]
        impl Last {}

        for tracking in [None, Some(true), Some(false)] {
            let full = tracking.is_some();
            let mut replay = Vec::new();
            let mut writer = empty_writer(&mut replay);
            writer.add_rewriter(First);
            if let Some(track) = tracking {
                writer.add_rewriter(Edit(track));
            }
            writer.add_rewriter(Last);
            super::load_selection_classes(&mut writer.parser);
            let class = writer.parser.context.classes.classes_vec[0].clone();
            writer.parser.context.entities.entities_vec[0] =
                Entity::new(0, 1, class, Default::default());
            let mut lengths = vec![8];
            let (_, changed) = writer
                .rewrite_entity_data(&[0, INPUT], 1, Some(&mut lengths))
                .unwrap();
            assert_eq!(changed, full);
            let entity = &writer.parser.context.entities.entities_vec[0];
            assert_eq!(FirstFields::get(entity).flag(), Some(true));
            assert_eq!(LastFields::get(entity).flag(), Some(true));
            assert_eq!(entity.get_property("target").is_ok(), full);
        }
    }

    #[test]
    fn declared_fields_rewrite_the_resolved_path() {
        crate::fields! {
            Targets { target: bool = "target" }
        }
        struct Flip;
        #[rewriter]
        impl Flip {
            #[rewrite_field(field = Targets::target)]
            fn flip(&mut self, value: bool) -> bool {
                !value
            }
        }
        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        let flip = writer.add_rewriter(Flip);
        assert!(!flip.field_rewrite_uses_name());
        assert!(flip.field_rewrite_filter()("CTest", None));
        assert!(!flip.field_rewrite_filter()("CTest", Some("target")));
        assert_eq!(
            writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
            [0, EDITED]
        );

        crate::fields! {
            Mark { value: bool = "x" }
        }
        struct SendNode;
        #[rewriter]
        impl SendNode {
            #[rewrite_field(field = Mark::value)]
            fn flip(&mut self, value: bool) -> bool {
                !value
            }
        }
        let mut serializer = Serializer::default();
        serializer.fields.push(Rc::new(SerializerField {
            var_name: "x".into(),
            send_node: Some(Rc::from("node")),
            field_type: Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
        let class = Rc::new(Class::new(3, "CMarked".into(), serializer.into()));
        let entity = Entity::new(0, 1, class.clone(), Default::default());
        let path = class.serializer.get_path("x").unwrap();
        assert_eq!(class.serializer.get_name(&path).as_ref(), "node.x");
        let mut send = SendNode;
        assert_eq!(
            DemoRewriter::replace_entity_field_by_path(
                &mut send,
                &Context::default(),
                EntityEvents::Updated,
                &entity,
                "node.x",
                Some(&path),
                &FieldValue::Boolean(false),
            ),
            Some(FieldValue::Boolean(true))
        );
    }

    #[test]
    fn descriptor_and_string_rewriters_do_not_share_an_alias() {
        use crate::entity::field::FieldPath;

        crate::fields! {
            Alias { value: bool = "x" }
        }
        struct Both;
        #[rewriter]
        impl Both {
            #[rewrite_field(field = Alias::value)]
            fn resolved(&mut self, _: bool) -> bool {
                true
            }

            #[rewrite_field(field = "x")]
            fn spelled(&mut self, _: bool) -> bool {
                false
            }
        }

        let mut serializer = Serializer::default();
        for send_node in [Some(Rc::from("node")), None] {
            serializer.fields.push(Rc::new(SerializerField {
                var_name: "x".into(),
                send_node,
                field_type: Rc::new(FieldType::new("bool")),
                model: FieldModel::Value,
                decoder: FieldDecoder::Boolean,
            }));
        }
        let class = Rc::new(Class::new(0, "CMarked".into(), serializer.into()));
        let entity = Entity::new(0, 1, class.clone(), Default::default());
        let resolved = class.serializer.get_path("x").unwrap();
        assert_eq!(class.serializer.get_name(&resolved).as_ref(), "node.x");
        let alias = FieldPath {
            path: [1, 0, 0, 0, 0, 0, 0],
            last: 0,
        };
        assert_eq!(class.serializer.get_name(&alias).as_ref(), "x");
        let mut both = Both;
        let mut rewrite = |name: &str, path: &FieldPath| {
            DemoRewriter::replace_entity_field_by_path(
                &mut both,
                &Context::default(),
                EntityEvents::Updated,
                &entity,
                name,
                Some(path),
                &FieldValue::Boolean(false),
            )
        };
        assert_eq!(
            rewrite("node.x", &resolved),
            Some(FieldValue::Boolean(true))
        );
        assert_eq!(rewrite("x", &alias), Some(FieldValue::Boolean(false)));
        assert_eq!(
            DemoRewriter::replace_entity_field(
                &mut both,
                &Context::default(),
                EntityEvents::Updated,
                &entity,
                "x",
                &FieldValue::Boolean(false),
            ),
            Some(FieldValue::Boolean(true))
        );
    }

    #[test]
    fn standalone_tracking_veto_preserves_replacements() {
        struct Tracking(bool);
        #[rewriter]
        impl Tracking {
            #[should_track_entity]
            fn track(&self) -> bool {
                self.0
            }
        }

        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        let gate = writer.add_rewriter(Tracking(false));
        struct Flip;
        #[rewriter]
        impl Flip {
            #[rewrite_field(field = "target")]
            fn flip(&self, value: bool) -> bool {
                !value
            }
        }
        writer.add_rewriter(Flip);
        for track in [false, true, false] {
            gate.borrow_mut().0 = track;
            assert_eq!(
                writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
                [0, EDITED]
            );
            let entity = &writer.parser.context.entities.entities_vec[0];
            assert_eq!(entity.get_property("last").is_ok(), track);
        }
    }

    #[test]
    fn writer_caches_class_eligibility_in_entity_subscriber_order() {
        use crate::writer::RewriteInterests;
        use std::cell::Cell;

        thread_local! {
            static CLASS_CHECKS: Cell<usize> = const { Cell::new(0) };
        }

        struct Packets;
        impl DemoRewriter for Packets {
            fn interests(&self) -> RewriteInterests {
                RewriteInterests::PACKET_MESSAGE
            }
        }

        struct Flip;
        impl DemoRewriter for Flip {
            fn interests(&self) -> RewriteInterests {
                RewriteInterests::ENTITY_FIELDS
            }

            fn field_rewrite_filter(&self) -> fn(&str, Option<&str>) -> bool {
                |class, field| {
                    if field.is_none() {
                        CLASS_CHECKS.with(|checks| checks.set(checks.get() + 1));
                    }
                    class == "CTest" && field.is_none_or(|name| name == "target")
                }
            }

            fn replace_entity_field(
                &mut self,
                _: &Context,
                _: EntityEvents,
                _: &Entity,
                name: &str,
                _: &FieldValue,
            ) -> Option<FieldValue> {
                (name == "target").then_some(FieldValue::Boolean(true))
            }
        }

        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(Packets);
        writer.add_rewriter(Other);
        writer.add_rewriter(Flip);
        for _ in 0..3 {
            assert_eq!(
                writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
                [0, EDITED]
            );
        }
        assert_eq!(CLASS_CHECKS.with(Cell::get), 1);
    }

    #[test]
    fn filtered_raw_callback_accepts_field_name_after_value() {
        struct Raw;
        #[rewriter]
        impl Raw {
            #[rewrite_field(field = "target")]
            fn flip(&mut self, value: &FieldValue, name: &str) -> bool {
                assert_eq!(name, "target");
                !value.bool()
            }
        }

        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(Raw);
        assert_eq!(
            writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
            [0, EDITED]
        );
    }

    #[test]
    fn raw_callbacks_remain_eligible_and_first_replacement_wins() {
        struct Mixed(usize);
        #[rewriter]
        impl Mixed {
            #[rewrite_field(field = "target")]
            fn later(&mut self, _: bool) -> bool {
                panic!("already replaced")
            }

            #[rewrite_field]
            fn raw(&mut self, value: &FieldValue, name: &str) -> Option<FieldValue> {
                assert!(matches!(name, "first" | "last"));
                assert!(matches!(value, FieldValue::Boolean(true)));
                self.0 += 1;
                None
            }
        }
        let mut replay = Vec::new();
        let mut writer = fixture(&mut replay);
        writer.add_rewriter(Edit(true));
        let mixed = writer.add_rewriter(Mixed(0));
        assert!(mixed.field_rewrite_filter()("CTest", Some("last")));
        assert_eq!(
            writer.rewrite_entity_data(&[0, INPUT], 1, None).unwrap().0,
            [0, EDITED]
        );
        assert_eq!(mixed.borrow().0, 2);
    }
}

mod packed_paths {
    use crate::entity::field::FieldPath;
    use crate::stream::field_path::FieldOp;
    use crate::stream::reader::{BitsReader, SliceReader};

    #[test]
    fn packed_pushes_consume_both_deltas_and_leave_the_next_bit() {
        for (op, width) in [
            (FieldOp::PushOneLeftDeltaNRightNonZeroPack6Bits, 3),
            (FieldOp::PushOneLeftDeltaNRightNonZeroPack8Bits, 4),
        ] {
            for left in 0..1u16 << width {
                for right in 0..1u16 << width {
                    let bytes = (left | (right << width) | (1 << (width * 2))).to_le_bytes();
                    let mut reader = SliceReader::new(&bytes);
                    reader.refill();
                    let mut path = FieldPath::default();
                    op.execute(&mut reader, &mut path);
                    // The initial path starts at -1.
                    assert_eq!(path.path[..2], [left + 1, right + 1]);
                    assert_eq!(path.last_index(), 1);
                    assert!(reader.read_bool());
                }
            }
        }
    }
}

mod path_reader {
    use crate::stream::reader::BitsReader;
    use crate::stream::reader::{FieldReader, SliceReader};

    #[test]
    fn path_increments_cross_lookahead_boundary_and_preserve_payload() {
        // 64 PlusOne codes, PlusTwo, PlusThree, PlusFour, Finish, then four payload bits.
        let bytes = [0, 0, 0, 0, 0, 0, 0, 0, 0x37, 0xed, 0x57];
        let mut reader = SliceReader::new(&bytes);
        let mut fields = FieldReader::default();
        assert_eq!(fields.read_paths(&mut reader), 67);
        for (path, index) in fields.paths_buf.iter().zip((0..64).chain([65, 68, 72])) {
            assert_eq!(path.path[0], index);
            assert_eq!(path.last_index(), 0);
        }
        assert_eq!(reader.read_bits(4), 5);
    }
}

#[cfg(feature = "entity-field-selection")]
fn selected_roots(class: &crate::Class) -> &[bool] {
    &class.selected.as_ref().unwrap().roots
}

#[cfg(feature = "entity-field-selection")]
fn load_selection_classes(parser: &mut Parser<'_>) {
    use crate::entity::field::{FieldDecoder, FieldModel, FieldType, Serializer, SerializerField};
    use crate::parser::DemoCommands;
    use crate::proto::{c_demo_class_info::ClassT, CDemoClassInfo};
    use std::rc::Rc;

    let mut serializer = Serializer::default();
    for name in ["first", "target", "last"] {
        serializer.fields.push(Rc::new(SerializerField {
            var_name: name.into(),
            send_node: None,
            field_type: Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
    }
    let serializer = Rc::new(serializer);
    let mut classes = CDemoClassInfo::default();
    for (id, name) in ["CTest", "COther"].into_iter().enumerate() {
        parser
            .context
            .serializers
            .insert(name.into(), serializer.clone());
        classes.classes.push(ClassT {
            class_id: Some(id as i32),
            network_name: Some(name.into()),
            ..Default::default()
        });
    }
    parser.dem_class_info(classes).unwrap();
}

#[cfg(feature = "entity-field-selection")]
#[test]
fn field_sets_accept_qualified_types_and_class_predicates() {
    mod sets {
        crate::fields! {
            pub(super) Players {
                hp[index]: u32 = "players.*.hp",
                pos: f32 = "body.x",
            }
        }
    }
    struct Selected;
    #[observer]
    #[crate::track_fields(class = starts_with("Team"), fields = sets::Players)]
    impl Selected {}

    let class = crate::Class::new(1, "TeamBlue".into(), Default::default());
    let entity = crate::Entity::new(1, 1, class.into(), Default::default());
    let fields = sets::Players::get(&entity);
    assert_eq!(fields.hp(0), None);
    assert_eq!(fields.pos(), None);

    let [(matches, paths)] = Selected.tracked_field_sets() else {
        panic!()
    };
    assert!(matches("TeamBlue"));
    assert!(!matches("Other"));
    assert_eq!(paths.len(), 2);
    assert!(Selected.field_tracking_filter().is_none());
}

#[cfg(feature = "entity-field-selection")]
#[test]
fn grouped_sets_share_a_class_predicate() {
    struct Grouped;
    #[observer]
    #[crate::track_fields(
        class = starts_with("CDOTA_Unit_Hero_"),
        fields = [FirstFields, TargetFields]
    )]
    #[crate::track_fields([LastFields])]
    impl Grouped {}

    let sets = Grouped.tracked_field_sets();
    assert_eq!(sets.len(), 3);
    assert!(sets[0].0("CDOTA_Unit_Hero_Axe"));
    assert!(!sets[0].0("CDOTA_Item"));
    assert!(sets[1].0("CDOTA_Unit_Hero_Axe"));
    assert!(sets[2].0("CDOTA_Item"));
}

#[cfg(feature = "entity-field-selection")]
#[test]
fn entity_callbacks_select_their_field_sets() {
    use crate::prelude::*;

    struct Items(Vec<&'static str>);
    #[observer]
    #[track_fields(FirstFields)]
    impl Items {
        #[on_entity(class = "CDOTA_Item", fields = TargetFields)]
        fn item(&mut self, _: &Entity) -> ObserverResult {
            self.0.push("item");
            Ok(())
        }

        #[on_entity(fields = [LastFields, FirstFields])]
        fn rest(&mut self, _: &Entity) -> ObserverResult {
            self.0.push("rest");
            Ok(())
        }

        #[on_entity]
        fn all(&mut self, _: &Entity) -> ObserverResult {
            self.0.push("all");
            Ok(())
        }
    }

    let sets = Items(Vec::new()).tracked_field_sets();
    assert_eq!(sets.len(), 4);
    assert!(sets[0].0("Other"));
    assert!(sets[1].0("CDOTA_Item"));
    assert!(!sets[1].0("Other"));
    assert!(sets[2].0("Other"));
    assert!(sets[3].0("Other"));
    assert!(Items(Vec::new()).field_tracking_filter().is_none());

    let mut items = Items(Vec::new());
    let ctx = Context::default();
    for name in ["CDOTA_Item", "Other"] {
        let entity = Entity {
            class: crate::Class::new(0, name.into(), Default::default()).into(),
            ..Default::default()
        };
        items
            .on_entity(&ctx, EntityEvents::Created, &entity)
            .unwrap();
    }
    assert_eq!(items.0, ["item", "rest", "all", "rest", "all"]);
}

#[cfg(feature = "entity-field-selection")]
crate::fields! { pub FirstFields { first: bool = "first" } }
#[cfg(feature = "entity-field-selection")]
crate::fields! { pub LastFields { last: bool = "last" } }
#[cfg(feature = "entity-field-selection")]
crate::fields! { pub TargetFields { target: bool = "target" } }

#[cfg(feature = "entity-field-selection")]
#[test]
fn observers_share_selected_fields_unless_one_needs_full_state() {
    use source2_demo_macros::{track_fields, uses_entities};

    struct First;
    #[observer]
    #[track_fields(class = "CTest", fields = FirstFields)]
    #[track_fields(class = "COther", fields = FirstFields)]
    #[track_fields(class = "COther", fields = TargetFields)]
    impl First {}

    struct Last;
    #[observer]
    #[track_fields(LastFields)]
    impl Last {}

    struct Full;
    #[observer]
    #[uses_entities]
    impl Full {}

    struct Passive;
    #[observer]
    impl Passive {}

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.add_observer(First);
    parser.add_observer(Passive);
    parser.add_observer(Last);
    assert!(parser.global_mask.contains(Interests::ENTITY_STATE));
    load_selection_classes(&mut parser);
    let classes = &parser.context.classes.classes_vec;
    let class = &classes[0];
    let entity = crate::Entity::new(1, 1, class.clone(), Default::default());
    assert_eq!(FirstFields::get(&entity).first(), None);
    assert_eq!(LastFields::get(&entity).last(), None);
    assert_eq!(TargetFields::get(&entity).target(), None);
    assert_eq!(selected_roots(class), [true, false, true]);
    assert_eq!(selected_roots(&classes[1]), [true; 3]);

    for full_first in [true, false] {
        let mut parser = Parser::from_slice(&replay).unwrap();
        if full_first {
            parser.add_observer(Full);
        }
        parser.add_observer(First);
        if !full_first {
            parser.add_observer(Full);
        }
        parser.add_observer(Last);
        load_selection_classes(&mut parser);
        assert!(parser
            .context
            .classes
            .classes_vec
            .iter()
            .all(|c| c.selected.is_none()));
    }
}

#[cfg(feature = "entity-field-selection")]
#[test]
fn single_field_selection_preserves_the_next_payload() {
    use crate::entity::field::FieldState;

    struct Selected;
    #[observer]
    #[crate::track_fields(class = "CTest", fields = FirstFields)]
    #[crate::track_fields(class = "COther", fields = LastFields)]
    impl Selected {}

    let replay = minimal_replay();
    let mut parser = crate::Parser::from_slice(&replay).unwrap();
    parser.add_observer(Selected);
    load_selection_classes(&mut parser);

    for class in &parser.context.classes.classes_vec {
        let mut state = FieldState::default();
        let mut writes = 0;
        // PlusOne, Finish, true, then four bits belonging to the next payload.
        let mut reader = SliceReader::new(&[0b1010_1010]);
        parser
            .field_reader
            .read_fields_with(&mut reader, class, &mut state, Some(4), |_, _, _| {
                writes += 1
            });
        assert_eq!(reader.read_bits(4), 0b1010);
        let first = class.serializer.get_path("first").unwrap();
        let retained = class.name() == "CTest";
        assert_eq!(writes, usize::from(retained));
        assert_eq!(
            state.get_value(&first),
            retained.then_some(&FieldValue::Boolean(true))
        );
    }
}

#[cfg(feature = "entity-field-selection")]
#[test]
fn selected_fields_preserve_alignment_and_capture_only_selected_writes() {
    use crate::entity::field::FieldState;
    let replay = minimal_replay();
    let mut parser = crate::Parser::from_slice(&replay).unwrap();
    struct Selected;
    #[observer]
    #[source2_demo_macros::track_fields(class = "CTest", fields = TargetFields)]
    impl Selected {}
    parser.add_observer(Selected);
    load_selection_classes(&mut parser);
    for class in &parser.context.classes.classes_vec {
        let serializer = &class.serializer;
        for bits in [None, Some(8)] {
            let mut state = FieldState::default();
            let mut writes = Vec::new();
            // Three PlusOne codes, finish and three boolean values, starting at bit two.
            let mut reader = SliceReader::new(&[0b1010_0000, 0b0101_0110]);
            reader.skip_bits(2);
            parser.field_reader.read_fields_with(
                &mut reader,
                class,
                &mut state,
                bits,
                |path, _, _| writes.push(path.path[0]),
            );
            assert_eq!(reader.read_bits(6), 0b010101);
            assert!(state
                .get_value(&serializer.get_path("first").unwrap())
                .is_none());
            assert!(state
                .get_value(&serializer.get_path("last").unwrap())
                .is_none());
            if class.id() == 0 {
                assert_eq!(writes, [1]);
                assert!(matches!(
                    state.get_value(&serializer.get_path("target").unwrap()),
                    Some(FieldValue::Boolean(false))
                ));
            } else {
                assert!(writes.is_empty());
                assert!(state.children().is_empty());
            }
        }
    }
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn tracked_state_includes_callback_fields_without_broadening_callbacks() {
    use crate::prelude::*;

    struct Combined(Vec<String>);
    #[observer]
    #[track_fields(FirstFields)]
    impl Combined {
        #[on_field_update(class = "CTest", field = any("target", "items.0001.health"))]
        fn changed(&mut self, update: &EntityFieldUpdate) -> ObserverResult {
            self.0.push(update.name.clone());
            Ok(())
        }

        #[on_field_update(class = "COther", field = ends_with("last"))]
        fn other(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
            panic!("wrong class")
        }
    }

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.add_observer(Combined(Vec::new()));
    load_selection_classes(&mut parser);
    let classes = &parser.context.classes.classes_vec;
    assert_eq!(selected_roots(&classes[0]), [true, true, false]);
    assert_eq!(selected_roots(&classes[1]), [true, false, true]);
    let keep = observer.borrow().field_tracking_filter().unwrap();
    assert!(keep("CTest", "items", true));
    assert!(!keep("CTest", "item", true));
    assert!(!keep("CTest", "items", false));
    assert!(keep("COther", "nested", true));
    parser.context.entities.entities_vec[0].class = classes[0].clone();
    let mut reader = SliceReader::new(&[0b1010_0000, 0b0101_0110]);
    reader.skip_bits(2);
    parser
        .read_entity_fields(&mut reader, 0, Some(8), crate::EntityEvents::Updated)
        .unwrap();
    assert_eq!(observer.borrow().0, ["target"]);
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn unrestricted_callbacks_require_full_state_and_updates_alone_never_limit_state() {
    use crate::prelude::*;

    struct All;
    #[observer]
    #[track_fields(FirstFields)]
    impl All {
        #[on_field_update]
        fn all(&mut self, _: &[EntityFieldUpdate]) -> ObserverResult {
            Ok(())
        }
    }

    struct UpdatesOnly;
    #[observer]
    impl UpdatesOnly {
        #[on_field_update(field = "target")]
        fn changed(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
            Ok(())
        }
    }

    assert!(All.field_tracking_filter().is_none());
    assert!(UpdatesOnly.field_tracking_filter().is_none());
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn descriptor_only_callbacks_keep_full_state() {
    use crate::prelude::*;

    struct Health;
    #[observer]
    impl Health {
        #[on_field_update(field = TargetFields::target)]
        fn changed(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
            Ok(())
        }
    }

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.add_observer(Health);
    assert!(observer.borrow().field_tracking_filter().is_none());
    assert!(observer.borrow().tracked_field_sets().is_empty());
    load_selection_classes(&mut parser);
    assert!(parser
        .context
        .classes
        .classes_vec
        .iter()
        .all(|class| class.selected.is_none()));
    let class = &parser.context.classes.classes_vec[0];
    let paths = observer.borrow().field_path_filter().unwrap();
    assert!(paths(class, &class.serializer.get_path("target").unwrap()));
    assert!(!paths(class, &class.serializer.get_path("first").unwrap()));
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn declared_field_updates_select_only_that_path() {
    use crate::prelude::*;

    struct Precise(Vec<String>);
    #[observer]
    #[track_fields(FirstFields)]
    impl Precise {
        #[on_field_update(class = "CTest", field = TargetFields::target)]
        fn changed(&mut self, update: &EntityFieldUpdate) -> ObserverResult {
            self.0.push(update.name.clone());
            Ok(())
        }
    }

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.add_observer(Precise(Vec::new()));
    assert!(observer.borrow().field_tracking_filter().is_none());
    load_selection_classes(&mut parser);
    let classes = &parser.context.classes.classes_vec;
    assert_eq!(selected_roots(&classes[0]), [true, true, false]);
    assert_eq!(selected_roots(&classes[1]), [true, false, false]);
    parser.context.entities.entities_vec[0].class = classes[0].clone();
    let mut reader = SliceReader::new(&[0b1010_0000, 0b0101_0110]);
    reader.skip_bits(2);
    parser
        .read_entity_fields(&mut reader, 0, Some(8), crate::EntityEvents::Updated)
        .unwrap();
    assert_eq!(observer.borrow().0, ["target"]);
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn descriptor_conjunctions_select_only_those_paths() {
    use crate::prelude::*;

    struct Both;
    #[observer]
    #[track_fields(FirstFields)]
    impl Both {
        #[on_field_update(class = "CTest", field = all(TargetFields::target, LastFields::last))]
        fn changed(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
            Ok(())
        }
    }

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.add_observer(Both);
    assert!(observer.borrow().field_tracking_filter().is_none());
    load_selection_classes(&mut parser);
    let classes = &parser.context.classes.classes_vec;
    assert_eq!(selected_roots(&classes[0]), [true, true, true]);
    assert_eq!(selected_roots(&classes[1]), [true, false, false]);
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn negated_descriptors_keep_every_other_root() {
    use crate::prelude::*;

    struct Excluded(Vec<String>);
    #[observer]
    #[track_fields(FirstFields)]
    impl Excluded {
        #[on_field_update(field = not(TargetFields::target))]
        fn changed(&mut self, update: &EntityFieldUpdate) -> ObserverResult {
            self.0.push(update.name.clone());
            Ok(())
        }
    }

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    let observer = parser.add_observer(Excluded(Vec::new()));
    assert!(observer.borrow().field_tracking_filter().is_some());
    load_selection_classes(&mut parser);
    let classes = &parser.context.classes.classes_vec;
    assert_eq!(selected_roots(&classes[0]), [true, false, true]);
    assert_eq!(selected_roots(&classes[1]), [true, false, true]);
    parser.context.entities.entities_vec[0].class = classes[0].clone();
    let mut reader = SliceReader::new(&[0b1010_0000, 0b0101_0110]);
    reader.skip_bits(2);
    parser
        .read_entity_fields(&mut reader, 0, Some(8), crate::EntityEvents::Updated)
        .unwrap();
    assert_eq!(observer.borrow().0, ["first", "last"]);
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn nested_negation_keeps_a_qualified_field() {
    use crate::entity::field::{FieldDecoder, FieldModel, FieldType, Serializer, SerializerField};
    use crate::parser::DemoCommands;
    use crate::prelude::*;
    use crate::proto::{c_demo_class_info::ClassT, CDemoClassInfo};
    use std::rc::Rc;

    struct Watch;
    #[observer]
    #[track_fields(FirstFields)]
    impl Watch {
        #[on_field_update(field = not(not(TargetFields::target)))]
        fn watch(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
            Ok(())
        }
    }

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.add_observer(Watch);
    let mut serializer = Serializer::default();
    for name in ["first", "target", "last"] {
        serializer.fields.push(Rc::new(SerializerField {
            var_name: name.into(),
            send_node: Some("node".into()),
            field_type: Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
    }
    let serializer = Rc::new(serializer);
    let mut classes = CDemoClassInfo::default();
    parser
        .context
        .serializers
        .insert("CTest".into(), serializer);
    classes.classes.push(ClassT {
        class_id: Some(0),
        network_name: Some("CTest".into()),
        ..Default::default()
    });
    parser.dem_class_info(classes).unwrap();

    let class = &parser.context.classes.classes_vec[0];
    let path = class.serializer.get_path("target").unwrap();
    assert_eq!(class.serializer.get_name(&path).as_ref(), "node.target");
    assert!(Watch.field_path_filter().unwrap()(class, &path));
    assert!(class.selected.as_ref().unwrap().retains(&path));
}

#[cfg(all(feature = "entity-field-selection", feature = "entity-field-updates"))]
#[test]
fn distributed_negation_keeps_a_qualified_field() {
    use crate::entity::field::{FieldDecoder, FieldModel, FieldType, Serializer, SerializerField};
    use crate::parser::DemoCommands;
    use crate::prelude::*;
    use crate::proto::{c_demo_class_info::ClassT, CDemoClassInfo};
    use std::rc::Rc;

    struct Watch;
    #[observer]
    #[track_fields(FirstFields)]
    impl Watch {
        #[on_field_update(field = not(any(not(TargetFields::target), "other")))]
        fn watch(&mut self, _: &EntityFieldUpdate) -> ObserverResult {
            Ok(())
        }
    }

    let replay = minimal_replay();
    let mut parser = Parser::from_slice(&replay).unwrap();
    parser.add_observer(Watch);
    let mut serializer = Serializer::default();
    for name in ["first", "target", "last"] {
        serializer.fields.push(Rc::new(SerializerField {
            var_name: name.into(),
            send_node: Some("node".into()),
            field_type: Rc::new(FieldType::new("bool")),
            model: FieldModel::Value,
            decoder: FieldDecoder::Boolean,
        }));
    }
    let serializer = Rc::new(serializer);
    let mut classes = CDemoClassInfo::default();
    parser
        .context
        .serializers
        .insert("CTest".into(), serializer);
    classes.classes.push(ClassT {
        class_id: Some(0),
        network_name: Some("CTest".into()),
        ..Default::default()
    });
    parser.dem_class_info(classes).unwrap();

    let class = &parser.context.classes.classes_vec[0];
    let target = class.serializer.get_path("target").unwrap();
    let first = class.serializer.get_path("first").unwrap();
    assert_eq!(class.serializer.get_name(&target).as_ref(), "node.target");
    let keep = Watch.field_path_filter().unwrap();
    assert!(keep(class, &target));
    assert!(!keep(class, &first));
    assert!(class.selected.as_ref().unwrap().retains(&target));
}

#[test]
fn named_observer_filters_preserve_exact_and_unfiltered_handlers() {
    use crate::prelude::*;
    struct Names(Vec<u8>);
    #[observer]
    impl Names {
        #[on_entity(class = all(starts_with("C"), not(ends_with("Pawn"))))]
        fn class(&mut self) -> ObserverResult {
            self.0.push(1);
            Ok(())
        }
        #[on_entity("CPlayerPawn")]
        fn pawn(&mut self) -> ObserverResult {
            self.0.push(2);
            Ok(())
        }
        #[on_string_table(name = any("userinfo", contains("Modifier")))]
        fn table(&mut self) -> ObserverResult {
            self.0.push(3);
            Ok(())
        }
        #[on_string_table]
        fn all(&mut self) -> ObserverResult {
            self.0.push(4);
            Ok(())
        }
        #[on_game_event(name = starts_with("player_"))]
        fn player(&mut self) -> ObserverResult {
            self.0.push(5);
            Ok(())
        }
    }
    let mut names = Names(Vec::new());
    let ctx = Context::default();
    for name in ["CTest", "CPlayerPawn"] {
        let entity = Entity {
            class: crate::Class::new(0, name.into(), Default::default()).into(),
            ..Default::default()
        };
        names
            .on_entity(&ctx, EntityEvents::Created, &entity)
            .unwrap();
    }
    for name in ["userinfo", "other"] {
        let table = StringTable {
            name: name.into(),
            ..Default::default()
        };
        names.on_string_table(&ctx, &table, &[]).unwrap();
    }
    let mut events = crate::proto::CSvcMsgGameEventList::default();
    events.descriptors.push(Default::default());
    events.descriptors[0].name = Some("player_death".into());
    let list = GameEventList::new(events);
    names
        .on_game_event(&ctx, &GameEvent::new(&list, Default::default()))
        .unwrap();
    assert_eq!(names.0, [1, 2, 3, 4, 4, 5]);
}

mod generic_handlers {
    struct Handler<'a, T>(&'a T);

    #[crate::observer]
    impl<'a, T> Handler<'a, T>
    where
        T: Copy,
    {
        #[crate::on_message]
        fn tick(&mut self, _: &crate::proto::CDemoSyncTick) -> crate::ObserverResult {
            let _ = *self.0;
            Ok(())
        }
    }

    #[crate::rewriter]
    impl<'a, T> Handler<'a, T>
    where
        T: Copy,
    {
        #[crate::should_track_entity]
        fn accept(&self, _: &source2_demo::EntityEvents) -> bool {
            true
        }
    }

    #[test]
    fn macros_preserve_generics_without_prelude_imports() {
        let handler = Handler(&42);
        assert!(crate::Observer::interests(&handler).contains(crate::Interests::DEMO_MESSAGE));
        assert!(crate::writer::DemoRewriter::interests(&handler)
            .contains(crate::writer::RewriteInterests::ENTITY_FIELDS));
    }
}
