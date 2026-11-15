//! 存檔系統單元測試

use super::components::*;
use super::save_loader::*;
use super::systems::*;
use crate::combat::WeaponType;
use crate::core::WeatherType;
use bevy::prelude::Vec3;
use std::path::PathBuf;

// ============================================================================
// SaveManager 測試
// ============================================================================

#[test]
fn test_save_manager_default() {
    let manager = SaveManager::default();

    assert_eq!(manager.max_slots, 10);
    assert_eq!(manager.current_slot, 0);
    assert!(manager.auto_save_enabled);
    assert_eq!(manager.auto_save_interval, 300.0);
    assert!(!manager.is_busy);
    assert_eq!(manager.slot_info.len(), 10);
}

#[test]
fn test_save_manager_save_directories() {
    let player_saves = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("IslandRampage")
        .join("saves");
    assert_eq!(SaveManager::default().save_directory, player_saves);

    // 遙控測試：寫到暫存目錄，不能碰玩家的存檔
    let remote = SaveManager::for_remote_testing().save_directory;
    assert!(remote.starts_with(std::env::temp_dir()));
    assert!(!remote.starts_with(&player_saves));
}

#[test]
fn test_save_manager_get_save_path() {
    let manager = SaveManager {
        save_directory: PathBuf::from("/test/saves"),
        ..SaveManager::default()
    };

    let path = manager.get_save_path(0);
    assert_eq!(path, PathBuf::from("/test/saves/save_00.json"));

    let path = manager.get_save_path(5);
    assert_eq!(path, PathBuf::from("/test/saves/save_05.json"));

    let path = manager.get_save_path(99);
    assert_eq!(path, PathBuf::from("/test/saves/save_99.json"));
}

#[test]
fn test_save_manager_get_auto_save_path() {
    let manager = SaveManager {
        save_directory: PathBuf::from("/test/saves"),
        ..SaveManager::default()
    };

    let path = manager.get_auto_save_path();
    assert_eq!(path, PathBuf::from("/test/saves/autosave.json"));
}

#[test]
fn test_save_manager_get_quick_save_path() {
    let manager = SaveManager {
        save_directory: PathBuf::from("/test/saves"),
        ..SaveManager::default()
    };

    let path = manager.get_quick_save_path();
    assert_eq!(path, PathBuf::from("/test/saves/quicksave.json"));
}

// ============================================================================
// SaveData 測試
// ============================================================================

#[test]
fn test_save_data_default() {
    let save_data = SaveData::default();

    assert_eq!(save_data.version, SAVE_VERSION);
    assert_eq!(save_data.timestamp, 0);
    assert_eq!(save_data.play_time_secs, 0.0);
}

#[test]
fn test_save_data_serialization() {
    let save_data = SaveData {
        version: SAVE_VERSION,
        timestamp: 1_234_567_890,
        play_time_secs: 3600.0,
        player: PlayerSaveData {
            position: [100.0, 0.0, 200.0],
            rotation_y: 1.5,
            health: 75.0,
            max_health: 100.0,
            armor: 50.0,
            cash: 5000,
            bank: 10000,
            weapons: vec![],
            current_weapon_index: 0,
            in_vehicle: false,
            current_vehicle_id: None,
            respect: 100,
        },
        world: WorldSaveData::default(),
        missions: MissionSaveData {
            flags: vec![("flag1".to_string(), true)],
            unlocked_items: vec!["item1".to_string()],
            unlocked_areas: vec!["area1".to_string()],
            ..Default::default()
        },
        stats: GameStatistics::default(),
    };

    // Serialize to JSON
    let json = serde_json::to_string(&save_data).expect("Serialization failed");

    // Deserialize back
    let loaded: SaveData = serde_json::from_str(&json).expect("Deserialization failed");

    assert_eq!(loaded.version, save_data.version);
    assert_eq!(loaded.timestamp, save_data.timestamp);
    assert_eq!(loaded.play_time_secs, save_data.play_time_secs);
    assert_eq!(loaded.player.position, save_data.player.position);
    assert_eq!(loaded.player.cash, save_data.player.cash);
}

// ============================================================================
// PlayerSaveData 測試
// ============================================================================

#[test]
fn test_player_save_data_default() {
    let player_data = PlayerSaveData::default();

    assert_eq!(player_data.position, [0.0, 0.0, 0.0]);
    assert_eq!(player_data.rotation_y, 0.0);
    assert_eq!(player_data.health, 0.0);
    assert!(!player_data.in_vehicle);
    assert!(player_data.current_vehicle_id.is_none());
}

#[test]
fn test_player_save_data_with_weapons() {
    let player_data = PlayerSaveData {
        weapons: vec![
            WeaponSaveData {
                weapon_type: WeaponType::Pistol,
                current_ammo: 12,
                reserve_ammo: 60,
            },
            WeaponSaveData {
                weapon_type: WeaponType::SMG,
                current_ammo: 30,
                reserve_ammo: 120,
            },
        ],
        ..Default::default()
    };

    let json = serde_json::to_string(&player_data).expect("Serialization failed");
    let loaded: PlayerSaveData = serde_json::from_str(&json).expect("Deserialization failed");

    assert_eq!(loaded.weapons.len(), 2);
    assert_eq!(loaded.weapons[0].weapon_type, WeaponType::Pistol);
    assert_eq!(loaded.weapons[0].current_ammo, 12);
    assert_eq!(loaded.weapons[1].weapon_type, WeaponType::SMG);
}

// ============================================================================
// WorldSaveData 測試
// ============================================================================

#[test]
fn test_world_save_data_default() {
    let world_data = WorldSaveData::default();

    assert_eq!(world_data.world_hour, 8.0);
    assert_eq!(world_data.weather, WeatherType::Clear);
    assert_eq!(world_data.weather_intensity, 1.0);
    assert_ne!(world_data.unlocked_safehouses, [] as [String; 0]);
}

#[test]
fn test_world_save_data_with_vehicles() {
    let world_data = WorldSaveData {
        owned_vehicles: vec![1, 2, 3],
        vehicle_modifications: vec![VehicleModificationSaveData {
            vehicle_id: 1001,
            engine_level: 2,
            transmission_level: 1,
            suspension_level: 0,
            brakes_level: 1,
            tires_level: 1,
            armor_level: 0,
            has_nitro: true,
            nitro_charge: 0.75,
            ..Default::default()
        }],
        ..Default::default()
    };

    let json = serde_json::to_string(&world_data).expect("Serialization failed");
    let loaded: WorldSaveData = serde_json::from_str(&json).expect("Deserialization failed");

    assert_eq!(loaded.owned_vehicles.len(), 3);
    assert_eq!(loaded.vehicle_modifications.len(), 1);
    assert_eq!(loaded.vehicle_modifications[0].engine_level, 2);
    assert!(loaded.vehicle_modifications[0].has_nitro);
}

// ============================================================================
// MissionSaveData 測試
// ============================================================================

#[test]
fn test_mission_save_data_default() {
    let mission_data = MissionSaveData::default();

    assert_eq!(mission_data.completed_missions, [] as [String; 0]);
    assert!(mission_data.active_mission.is_none());
    assert_eq!(mission_data.unlocked_missions, [] as [String; 0]);
}

#[test]
fn test_mission_save_data_with_progress() {
    let mission_data = MissionSaveData {
        completed_missions: vec!["mission_01".to_string(), "mission_02".to_string()],
        active_mission: Some("mission_03".to_string()),
        mission_progress: vec![("mission_03".to_string(), 2)],
        mission_ratings: vec![("mission_01".to_string(), 3), ("mission_02".to_string(), 2)],
        unlocked_missions: vec!["mission_03".to_string(), "mission_04".to_string()],
        npc_relationships: vec![("npc_01".to_string(), 50)],
        flags: vec![],
        unlocked_items: vec![],
        unlocked_areas: vec![],
        ..Default::default()
    };

    let json = serde_json::to_string(&mission_data).expect("Serialization failed");
    let loaded: MissionSaveData = serde_json::from_str(&json).expect("Deserialization failed");

    assert_eq!(loaded.completed_missions.len(), 2);
    assert_eq!(loaded.active_mission, Some("mission_03".to_string()));
    assert_eq!(loaded.mission_ratings.len(), 2);
}

// ============================================================================
// GameStatistics 測試
// ============================================================================

#[test]
fn test_game_statistics_default() {
    let stats = GameStatistics::default();

    assert_eq!(stats.enemies_killed, 0);
    assert_eq!(stats.headshots, 0);
    assert_eq!(stats.distance_driven, 0.0);
    assert_eq!(stats.missions_completed, 0);
    assert_eq!(stats.max_wanted_level_reached, 0);
}

#[test]
fn test_game_statistics_serialization() {
    let stats = GameStatistics {
        enemies_killed: 100,
        headshots: 25,
        distance_driven: 50000.0,
        distance_walked: 10000.0,
        missions_completed: 10,
        missions_failed: 2,
        total_money_earned: 500_000,
        total_money_spent: 300_000,
        max_wanted_level_reached: 4,
        police_killed: 15,
        vehicles_destroyed: 8,
    };

    let json = serde_json::to_string(&stats).expect("Serialization failed");
    let loaded: GameStatistics = serde_json::from_str(&json).expect("Deserialization failed");

    assert_eq!(loaded.enemies_killed, 100);
    assert_eq!(loaded.headshots, 25);
    assert_eq!(loaded.distance_driven, 50000.0);
    assert_eq!(loaded.max_wanted_level_reached, 4);
}

// ============================================================================
// VehicleModificationSaveData 測試
// ============================================================================

#[test]
fn test_vehicle_modification_save_data_default() {
    let mod_data = VehicleModificationSaveData::default();

    assert_eq!(mod_data.vehicle_id, 0);
    assert_eq!(mod_data.engine_level, 0);
    assert!(!mod_data.has_nitro);
    assert_eq!(mod_data.nitro_charge, 0.0);
}

// ============================================================================
// SaveType / LoadType 測試
// ============================================================================

#[test]
fn test_save_type_equality() {
    assert_eq!(SaveType::Slot, SaveType::Slot);
    assert_eq!(SaveType::QuickSave, SaveType::QuickSave);
    assert_eq!(SaveType::AutoSave, SaveType::AutoSave);
    assert_ne!(SaveType::Slot, SaveType::QuickSave);
}

#[test]
fn test_load_type_equality() {
    assert_eq!(LoadType::Slot, LoadType::Slot);
    assert_eq!(LoadType::QuickLoad, LoadType::QuickLoad);
    assert_eq!(LoadType::AutoSave, LoadType::AutoSave);
    assert_ne!(LoadType::Slot, LoadType::QuickLoad);
}

// ============================================================================
// SafehouseAutoSaveTracker 測試
// ============================================================================

#[test]
fn test_safehouse_tracker_default() {
    let tracker = SafehouseAutoSaveTracker::default();
    assert!(tracker.last_safehouse_id.is_none());
    assert_eq!(tracker.last_save_time, 0.0);
}

#[test]
fn test_safehouse_tracker_same_house_within_cooldown() {
    let tracker = SafehouseAutoSaveTracker {
        last_safehouse_id: Some("safehouse_a".to_string()),
        last_save_time: 10.0,
    };
    // 20 秒後（冷卻 30 秒），不應觸發
    let current_time = 30.0;
    let elapsed = current_time - tracker.last_save_time;
    assert!(elapsed <= SAFEHOUSE_SAVE_COOLDOWN);
}

#[test]
fn test_safehouse_tracker_same_house_after_cooldown() {
    let tracker = SafehouseAutoSaveTracker {
        last_safehouse_id: Some("safehouse_a".to_string()),
        last_save_time: 10.0,
    };
    // 45 秒後（冷卻 30 秒），應觸發
    let current_time = 55.0;
    let elapsed = current_time - tracker.last_save_time;
    assert!(elapsed > SAFEHOUSE_SAVE_COOLDOWN);
}

#[test]
fn test_safehouse_tracker_different_house_always_triggers() {
    let tracker = SafehouseAutoSaveTracker {
        last_safehouse_id: Some("safehouse_a".to_string()),
        last_save_time: 10.0,
    };
    // 不同安全屋 ID，不管冷卻
    let new_id = "safehouse_b";
    let is_different = tracker.last_safehouse_id.as_deref() != Some(new_id);
    assert!(is_different);
}

// ============================================================================
// AutoSaveReason 測試
// ============================================================================

#[test]
fn test_auto_save_reason_debug() {
    // 確保所有 variant 可以 Debug 列印
    let reasons = [
        AutoSaveReason::MissionComplete,
        AutoSaveReason::EnteredSafehouse,
        AutoSaveReason::Timer,
        AutoSaveReason::ImportantPurchase,
    ];
    for reason in &reasons {
        let debug_str = format!("{reason:?}");
        assert_ne!(debug_str, "");
    }
}

// ============================================================================
// 購買門檻常數測試
// ============================================================================

#[test]
#[allow(clippy::assertions_on_constants)]
fn test_important_purchase_threshold() {
    // 門檻為 $1000
    assert_eq!(IMPORTANT_PURCHASE_THRESHOLD, 1000);
    // 武器最便宜的手槍 $1500 應觸發
    assert!(1500 >= IMPORTANT_PURCHASE_THRESHOLD);
    // 便當 $80 不應觸發
    assert!(80 < IMPORTANT_PURCHASE_THRESHOLD);
    // 防彈背心 $500 不應觸發
    assert!(500 < IMPORTANT_PURCHASE_THRESHOLD);
}

#[test]
fn test_safehouse_trigger_distance() {
    // 5m 觸發距離
    assert_eq!(SAFEHOUSE_TRIGGER_DISTANCE_SQ, 25.0);
    // 4m 距離 → 16.0 < 25.0 → 在範圍內
    assert!(4.0_f32.powi(2) < SAFEHOUSE_TRIGGER_DISTANCE_SQ);
    // 6m 距離 → 36.0 > 25.0 → 超出範圍
    assert!(6.0_f32.powi(2) > SAFEHOUSE_TRIGGER_DISTANCE_SQ);
}

#[test]
fn test_safehouse_component_fields() {
    use bevy::prelude::Vec3;
    let safehouse = Safehouse {
        id: "test_safehouse".to_string(),
        name: "測試安全屋".to_string(),
        is_unlocked: true,
        save_point: Vec3::new(10.0, 0.0, 20.0),
    };
    assert_eq!(safehouse.id, "test_safehouse");
    assert!(safehouse.is_unlocked);
    assert_eq!(safehouse.save_point, Vec3::new(10.0, 0.0, 20.0));
}

// ============================================================================
// 破壞持久化測試
// ============================================================================

#[test]
fn test_world_save_data_destroyed_ids_default_empty() {
    let world_data = WorldSaveData::default();
    assert_eq!(world_data.destroyed_object_ids, [] as [u32; 0]);
}

#[test]
fn test_world_save_data_destroyed_ids_serialization() {
    let world_data = WorldSaveData {
        destroyed_object_ids: vec![0, 3, 7, 15],
        ..Default::default()
    };

    let json = serde_json::to_string(&world_data).expect("Serialization failed");
    let loaded: WorldSaveData = serde_json::from_str(&json).expect("Deserialization failed");

    assert_eq!(loaded.destroyed_object_ids, vec![0, 3, 7, 15]);
}

#[test]
fn test_world_save_data_destroyed_ids_backward_compat() {
    // 舊版存檔沒有 destroyed_object_ids 欄位，應預設為空
    let json = r#"{"world_hour":8.0,"weather":"Clear","weather_intensity":1.0,"unlocked_safehouses":[],"owned_vehicles":[],"vehicle_modifications":[]}"#;
    let loaded: WorldSaveData = serde_json::from_str(json).expect("Deserialization failed");
    assert_eq!(loaded.destroyed_object_ids, [] as [u32; 0]);
}

#[test]
fn test_save_version_bumped_for_the_new_map() {
    assert_eq!(SAVE_VERSION, 6);
    assert_eq!(MAP_REBUILD_SAVE_VERSION, 5);
}

/// 一份在車上、有已破壞物件的存檔
fn save_from_version(version: u32) -> SaveData {
    let mut data = SaveData {
        version,
        ..Default::default()
    };
    data.player.position = [30.0, 0.7, -40.0];
    data.player.rotation_y = 1.5;
    data.player.in_vehicle = true;
    data.player.current_vehicle_id = Some(2);
    data.player.cash = 1234;
    data.world.destroyed_object_ids = vec![3, 7];
    data
}

#[test]
fn old_map_save_moves_the_player_to_spawn_on_foot() {
    let spawn = Vec3::new(5.0, crate::world::PLAYER_RESPAWN_Y, -5.0);
    let migrated = migrate_old_map_save(save_from_version(3), spawn);
    assert_eq!(migrated.player.position, spawn.to_array());
    assert_eq!(migrated.player.rotation_y, 0.0);
    assert!(!migrated.player.in_vehicle);
    assert_eq!(migrated.player.current_vehicle_id, None);
}

#[test]
fn loading_an_old_map_save_puts_the_player_at_the_map_spawn() {
    // 讀檔任務完成、交給下一步套用之前，舊地圖的存檔已經搬到新地圖的出生點
    use bevy::prelude::App;
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool};

    let mut app = App::new();
    crate::world::install_map(&mut app);
    app.init_resource::<SaveManager>()
        .init_resource::<SaveTaskTracker>()
        .add_systems(bevy::prelude::Update, poll_load_task);
    let old_save = save_from_version(3);
    let task = AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move { Ok(old_save) });
    app.world_mut().resource_mut::<SaveTaskTracker>().load_task = Some(task);
    // 任務在別的執行緒跑：輪詢到它完成為止
    for _ in 0..400 {
        app.update();
        if app
            .world()
            .resource::<SaveTaskTracker>()
            .pending_load_data
            .is_some()
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let tracker = app.world().resource::<SaveTaskTracker>();
    let loaded = tracker.pending_load_data.as_ref().expect("讀檔任務完成");
    let spawn = crate::world::ximending_layout().spawn;
    assert_eq!(
        loaded.player.position,
        [spawn.x, crate::world::PLAYER_RESPAWN_Y, spawn.y]
    );
    assert!(!loaded.player.in_vehicle);
    assert_eq!(loaded.world.destroyed_object_ids, [] as [u32; 0]);
}

#[test]
fn old_map_save_forgets_destroyed_objects_but_keeps_the_rest() {
    let migrated = migrate_old_map_save(save_from_version(3), Vec3::ZERO);
    assert_eq!(migrated.world.destroyed_object_ids, [] as [u32; 0]);
    assert_eq!(migrated.player.cash, 1234);
}

#[test]
fn current_map_save_is_left_alone() {
    let migrated = migrate_old_map_save(save_from_version(SAVE_VERSION), Vec3::ZERO);
    assert_eq!(migrated.player.position, [30.0, 0.7, -40.0]);
    assert_eq!(migrated.player.rotation_y, 1.5);
    assert!(migrated.player.in_vehicle);
    assert_eq!(migrated.player.current_vehicle_id, Some(2));
    assert_eq!(migrated.world.destroyed_object_ids, [3, 7]);
}

#[test]
fn test_pending_destruction_restore_default() {
    let pending = PendingDestructionRestore::default();
    assert!(pending.ids.is_none());
}

#[test]
fn test_inconsistent_vehicle_state_serializes() {
    // in_vehicle=true 但 current_vehicle_id=None 是不一致狀態。
    // apply_vehicle_state() 會防禦性地回退為步行（需 Bevy World 環境才能測試完整行為）。
    // 此測試確保此不一致狀態可被序列化/反序列化（例如損壞的存檔）。
    let mut save = SaveData::default();
    save.player.in_vehicle = true;
    save.player.current_vehicle_id = None;

    let json = serde_json::to_string(&save).unwrap();
    let loaded: SaveData = serde_json::from_str(&json).unwrap();
    assert!(loaded.player.in_vehicle);
    assert!(loaded.player.current_vehicle_id.is_none());
}

#[test]
fn a_save_from_before_the_ground_level_change_only_has_the_player_lifted() {
    // 版本 5 是同一張地圖的存檔，只是站立高度比現在低（當時插在地面裡）：
    // 玩家的高度拉到站在路面上的高度，位置、朝向、已破壞物件清單都留著
    let before = save_from_version(5);
    let migrated = migrate_old_map_save(before.clone(), Vec3::ZERO);
    assert_eq!(
        migrated.player.position,
        [30.0, crate::world::PLAYER_RESPAWN_Y, -40.0]
    );
    assert_eq!(migrated.player.rotation_y, before.player.rotation_y);
    assert_ne!(before.world.destroyed_object_ids, [] as [u32; 0]);
    assert_eq!(
        migrated.world.destroyed_object_ids,
        before.world.destroyed_object_ids
    );
    // 存檔時人在高處（例如屋頂）的，高度不動
    let mut on_a_roof = save_from_version(5);
    on_a_roof.player.position = [30.0, 12.0, -40.0];
    let migrated = migrate_old_map_save(on_a_roof, Vec3::ZERO);
    assert_eq!(migrated.player.position, [30.0, 12.0, -40.0]);
}
