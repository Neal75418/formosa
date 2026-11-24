//! 傷害計算系統
//!
//! 處理傷害事件：掩體減免、護甲吸收、扣血、觸發死亡。

use bevy::prelude::*;

use super::effects::spawn_floating_damage_number;
use super::{DamageSystemQueries, DamageSystemResources};
use crate::ai::{CoverPoint, CoverSeeker};
use crate::audio::{play_hit_sound, AudioManager, WeaponSounds};
use crate::combat::components::*;
use crate::combat::health::*;
use crate::player::Player;
use crate::ui::{
    trigger_damage_indicator, ChineseFont, DamageIndicatorState, FloatingDamageNumber,
    FloatingDamageTracker, NotificationQueue,
};

// ============================================================================
// 傷害計算常數
// ============================================================================
/// 命中標記顯示時長（秒）
const HIT_MARKER_DURATION: f32 = 0.2;
/// 浮動傷害數字頭頂偏移
const FLOATING_DAMAGE_HEAD_OFFSET: f32 = 1.8;
/// 預設受傷位置 Y 偏移
const DEFAULT_HIT_POSITION_Y_OFFSET: f32 = 1.2;
/// 命中位置浮動偏移（Y 軸）
const FLOATING_DAMAGE_HIT_OFFSET: f32 = 0.3;

// ============================================================================
// 傷害系統輔助函數
// ============================================================================

/// 計算掩體傷害減免（含攻擊方向檢測）
#[inline]
fn calculate_cover_reduction(
    seeker: Option<&CoverSeeker>,
    cover_point_query: &Query<&CoverPoint>,
    attacker: Option<Entity>,
    target_pos: Vec3,
    transform_query: &Query<&Transform>,
) -> f32 {
    let Some(seeker) = seeker else { return 0.0 };
    if !seeker.is_in_cover || seeker.is_peeking {
        return 0.0;
    }
    let Some(cover_entity) = seeker.target_cover else {
        return 0.0;
    };
    let Ok(cover) = cover_point_query.get(cover_entity) else {
        return 0.0;
    };

    // 檢查攻擊方向是否與掩體保護方向一致
    if let Some(attacker_transform) = attacker.and_then(|e| transform_query.get(e).ok()) {
        let attack_dir = target_pos - attacker_transform.translation;
        let attack_dir_2d = Vec3::new(attack_dir.x, 0.0, attack_dir.z).normalize_or_zero();
        let cover_dir_2d =
            Vec3::new(cover.cover_direction.x, 0.0, cover.cover_direction.z).normalize_or_zero();

        // 如果攻擊從掩體背面來（夾角 > 90°），掩體無效
        if attack_dir_2d.dot(cover_dir_2d) < 0.0 {
            return 0.0;
        }
    }

    cover.damage_reduction
}

/// 護甲吸收結果
struct ArmorAbsorptionResult {
    damage_after_armor: f32,
    was_hit: bool,
    was_broken: bool,
}

/// 處理護甲傷害吸收
#[inline]
fn process_armor_absorption(armor: &mut Option<Mut<Armor>>, damage: f32) -> ArmorAbsorptionResult {
    let Some(ref mut armor) = armor else {
        return ArmorAbsorptionResult {
            damage_after_armor: damage,
            was_hit: false,
            was_broken: false,
        };
    };

    let armor_before = armor.current;
    let damage_after = armor.absorb_damage(damage);

    ArmorAbsorptionResult {
        damage_after_armor: damage_after,
        was_hit: armor_before > 0.0,
        was_broken: armor_before > 0.0 && armor.current <= 0.0,
    }
}

/// 發送護甲破碎事件
#[inline]
fn send_armor_break_event(
    armor_result: &ArmorAbsorptionResult,
    target: Entity,
    hit_position: Option<Vec3>,
    transform_query: &Query<&Transform>,
    armor_break_events: &mut MessageWriter<ArmorBreakEvent>,
) {
    if !armor_result.was_hit {
        return;
    }
    let Ok(target_transform) = transform_query.get(target) else {
        return;
    };

    let hit_pos = hit_position
        .unwrap_or(target_transform.translation + Vec3::Y * DEFAULT_HIT_POSITION_Y_OFFSET);
    armor_break_events.write(ArmorBreakEvent {
        position: hit_pos,
        is_full_break: armor_result.was_broken,
    });
}

/// 計算擊中方向
#[inline]
fn calculate_hit_direction(
    attacker: Option<Entity>,
    target: Entity,
    transform_query: &Query<&Transform>,
) -> Vec3 {
    let Some(attacker) = attacker else {
        return Vec3::NEG_Z;
    };
    let Ok(target_transform) = transform_query.get(target) else {
        return Vec3::NEG_Z;
    };
    let Ok(attacker_transform) = transform_query.get(attacker) else {
        return Vec3::NEG_Z;
    };

    (target_transform.translation - attacker_transform.translation).normalize_or_zero()
}

/// 觸發受傷反應
#[inline]
fn trigger_hit_reaction(
    hit_reaction: &mut Option<Mut<HitReaction>>,
    damage_dealt: f32,
    attacker: Option<Entity>,
    target: Entity,
    is_headshot: bool,
    force_knockback: bool,
    transform_query: &Query<&Transform>,
) {
    /// 連擊終結技的最低擊退傷害值（確保超過 Knockback 門檻 40.0）
    const FINISHER_KNOCKBACK_FORCE: f32 = 50.0;

    let Some(ref mut reaction) = hit_reaction else {
        return;
    };
    let hit_direction = calculate_hit_direction(attacker, target, transform_query);

    if force_knockback {
        // 連擊終結技：取實際傷害與最低擊退力的較大值
        reaction.trigger(
            damage_dealt.max(FINISHER_KNOCKBACK_FORCE),
            hit_direction,
            false,
        );
    } else {
        reaction.trigger(damage_dealt, hit_direction, is_headshot);
    }
}

/// 處理玩家受傷通知
#[inline]
fn handle_player_damage_notification(
    target: Entity,
    damage_dealt: f32,
    attacker: Option<Entity>,
    player_query: &Query<Entity, With<Player>>,
    transform_query: &Query<&Transform>,
    notifications: &mut NotificationQueue,
    damage_indicator: &mut DamageIndicatorState,
) {
    if player_query.get(target).is_err() {
        return;
    }
    notifications.warning(format!("-{damage_dealt:.0} HP"));

    // 計算傷害方向（從玩家指向攻擊者）
    let direction = calculate_damage_direction(target, attacker, transform_query);
    trigger_damage_indicator(damage_indicator, damage_dealt, direction);
}

/// 計算傷害方向（用於 UI 指示器）
/// 返回從玩家指向攻擊者的 2D 方向（XZ 平面投影到螢幕座標）
#[inline]
fn calculate_damage_direction(
    target: Entity,
    attacker: Option<Entity>,
    transform_query: &Query<&Transform>,
) -> Option<Vec2> {
    let attacker_entity = attacker?;
    let target_transform = transform_query.get(target).ok()?;
    let attacker_transform = transform_query.get(attacker_entity).ok()?;
    screen_direction(target_transform, attacker_transform.translation)
}

/// 攻擊者在玩家的哪個方向，換成受傷指示器用的螢幕方向
fn screen_direction(target_transform: &Transform, attacker_pos: Vec3) -> Option<Vec2> {
    // 距離太近時無法判斷方向（避免除以零和不穩定的方向）
    // 閾值 0.25 = 0.5m 距離的平方，近戰/爆炸時返回 None
    const MIN_DIRECTION_DISTANCE_SQ: f32 = 0.25;

    // 世界座標方向（XZ 平面）
    let world_dir = attacker_pos - target_transform.translation;
    let world_dir_2d = Vec2::new(world_dir.x, world_dir.z);

    if world_dir_2d.length_squared() < MIN_DIRECTION_DISTANCE_SQ {
        return None;
    }

    // 轉換為相對於玩家面向的方向（角色模型正面是本地 +Z，不是 Bevy 的 forward）
    let player_forward = Player::facing(target_transform);
    let player_right = player_forward.cross(Vec3::Y);

    // 投影到玩家的前後左右
    let forward_component = world_dir.x * player_forward.x + world_dir.z * player_forward.z;
    let right_component = world_dir.x * player_right.x + world_dir.z * player_right.z;

    // 螢幕座標 y 往下：前方是 −y（亮上緣）、右方是 +x（亮右緣）
    let screen_dir = Vec2::new(right_component, -forward_component).normalize_or_zero();

    Some(screen_dir)
}

/// 處理命中標記和音效
#[inline]
#[allow(clippy::ref_option)]
fn handle_hit_marker_and_sound(
    is_headshot: bool,
    combat_state: &mut CombatState,
    commands: &mut Commands,
    weapon_sounds: &Option<Res<WeaponSounds>>,
    audio_manager: &AudioManager,
) {
    combat_state.hit_marker_timer = HIT_MARKER_DURATION;
    combat_state.hit_marker_headshot = is_headshot;

    if let Some(ref sounds) = weapon_sounds {
        play_hit_sound(commands, sounds, audio_manager, is_headshot);
    }
}

/// 計算浮動傷害數字位置
#[inline]
fn get_floating_damage_position(
    hit_position: Option<Vec3>,
    target: Entity,
    transform_query: &Query<&Transform>,
) -> Option<Vec3> {
    if let Some(hit_pos) = hit_position {
        return Some(hit_pos + Vec3::Y * FLOATING_DAMAGE_HIT_OFFSET);
    }
    transform_query
        .get(target)
        .ok()
        .map(|t| t.translation + Vec3::Y * FLOATING_DAMAGE_HEAD_OFFSET)
}

/// 生成浮動傷害數字
#[inline]
#[allow(clippy::ref_option)]
fn spawn_floating_damage_if_possible(
    commands: &mut Commands,
    damage_pos: Vec3,
    damage_dealt: f32,
    is_headshot: bool,
    damage_tracker: &mut FloatingDamageTracker,
    font: &Option<Res<ChineseFont>>,
) {
    if damage_tracker.active_count >= damage_tracker.max_count {
        return;
    }
    let Some(ref chinese_font) = font else { return };

    let offset = damage_tracker.next_offset();
    let floating_damage =
        FloatingDamageNumber::new(damage_pos, damage_dealt, is_headshot).with_offset(offset);

    spawn_floating_damage_number(commands, floating_damage, chinese_font);
    damage_tracker.active_count += 1;
}

/// 處理玩家攻擊敵人的效果（命中標記、音效、浮動傷害）
fn handle_player_hit_enemy(
    event: &DamageEvent,
    damage_dealt: f32,
    player_entity: Option<Entity>,
    enemy_query: &Query<Entity, With<Enemy>>,
    transform_query: &Query<&Transform>,
    res: &mut DamageSystemResources,
    commands: &mut Commands,
) {
    let Some(player) = player_entity else { return };
    if event.attacker != Some(player) || enemy_query.get(event.target).is_err() {
        return;
    }

    handle_hit_marker_and_sound(
        event.is_headshot,
        &mut res.combat_state,
        commands,
        &res.weapon_sounds,
        &res.audio_manager,
    );

    let Some(damage_pos) =
        get_floating_damage_position(event.hit_position, event.target, transform_query)
    else {
        return;
    };

    spawn_floating_damage_if_possible(
        commands,
        damage_pos,
        damage_dealt,
        event.is_headshot,
        &mut res.damage_tracker,
        &res.font,
    );
}

/// 計算死亡時的擊中方向
#[inline]
fn calculate_death_hit_direction(
    attacker: Option<Entity>,
    target: Entity,
    transform_query: &Query<&Transform>,
) -> Option<Vec3> {
    let default_dir = Some(Vec3::new(0.0, 0.2, -1.0).normalize());

    let Some(attacker) = attacker else {
        return default_dir;
    };
    let Ok(target_transform) = transform_query.get(target) else {
        return default_dir;
    };
    let Ok(attacker_transform) = transform_query.get(attacker) else {
        return default_dir;
    };

    let dir = target_transform.translation - attacker_transform.translation;
    Some(Vec3::new(dir.x, 0.3, dir.z).normalize_or_zero())
}

/// 計算格擋傷害減免
///
/// 回傳 (減免後傷害倍率, 是否精準格擋)。
/// 僅對近戰傷害生效；遠程/爆炸傷害無法格擋。
#[inline]
fn calculate_block_reduction(
    block_state: &BlockState,
    source: DamageSource,
    current_time: f32,
) -> (f32, bool) {
    // 只能格擋近戰攻擊
    if source != DamageSource::Melee || !block_state.is_blocking {
        return (1.0, false);
    }

    if block_state.is_parry_window(current_time) {
        // 精準格擋：完全擋住
        (0.0, true)
    } else {
        // 普通格擋：減免 60% 傷害
        (1.0 - BLOCK_DAMAGE_REDUCTION, false)
    }
}

/// 傷害處理系統
pub fn damage_system(
    mut damage_events: MessageReader<DamageEvent>,
    mut death_events: MessageWriter<DeathEvent>,
    mut armor_break_events: MessageWriter<ArmorBreakEvent>,
    mut commands: Commands,
    mut queries: DamageSystemQueries,
    mut res: DamageSystemResources,
) {
    let current_time = res.time.elapsed_secs();
    let player_entity = queries.players.single().ok();

    for event in damage_events.read() {
        let Ok((mut health, mut armor, cover_seeker, mut hit_reaction)) =
            queries.health.get_mut(event.target)
        else {
            continue;
        };
        // 已經死掉的（同一幀被前一顆子彈打死，或更早就死了、還留在場上的警察）這一下不再算一次死亡
        let was_alive = !health.is_dead();

        // 計算掩體傷害減免（含攻擊方向檢測）
        let target_pos = queries
            .transforms
            .get(event.target)
            .map_or(Vec3::ZERO, |t| t.translation);
        let cover_reduction = calculate_cover_reduction(
            cover_seeker,
            &queries.cover_points,
            event.attacker,
            target_pos,
            &queries.transforms,
        );
        let mut actual_damage = event.amount * (1.0 - cover_reduction);

        // 格擋/精準格擋減免（僅玩家、僅近戰傷害）
        let is_player_target = queries.players.get(event.target).is_ok();
        if is_player_target {
            let (block_mult, is_parry) =
                calculate_block_reduction(&res.block_state, event.source, current_time);
            if block_mult < 1.0 {
                actual_damage *= block_mult;
                // 扣除體力
                if let Ok(mut stamina) = queries.stamina.get_mut(event.target) {
                    let cost = if is_parry {
                        PARRY_STAMINA_COST
                    } else {
                        BLOCK_STAMINA_COST
                    };
                    stamina.current = (stamina.current - cost).max(0.0);
                }
                if is_parry {
                    res.block_state.activate_counter(current_time);
                    res.notifications.success("精準格擋！反擊就緒");
                } else {
                    res.notifications.info("格擋");
                }
            }
        }

        // 處理護甲吸收
        let armor_result = process_armor_absorption(&mut armor, actual_damage);
        send_armor_break_event(
            &armor_result,
            event.target,
            event.hit_position,
            &queries.transforms,
            &mut armor_break_events,
        );

        // 扣血
        let damage_dealt = health.take_damage(armor_result.damage_after_armor, current_time);

        // 觸發受傷反應
        trigger_hit_reaction(
            &mut hit_reaction,
            damage_dealt,
            event.attacker,
            event.target,
            event.is_headshot,
            event.force_knockback,
            &queries.transforms,
        );

        // 玩家受傷通知（含方向指示器）
        handle_player_damage_notification(
            event.target,
            damage_dealt,
            event.attacker,
            &queries.players,
            &queries.transforms,
            &mut res.notifications,
            &mut res.damage_indicator,
        );

        // 玩家攻擊敵人的效果
        handle_player_hit_enemy(
            event,
            damage_dealt,
            player_entity,
            &queries.enemies,
            &queries.transforms,
            &mut res,
            &mut commands,
        );

        // 檢查死亡
        if was_alive && health.is_dead() {
            let hit_direction =
                calculate_death_hit_direction(event.attacker, event.target, &queries.transforms);
            death_events.write(DeathEvent {
                entity: event.target,
                killer: event.attacker,
                cause: event.source,
                hit_direction,
                is_headshot: event.is_headshot,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    #[test]
    fn damage_direction_is_relative_to_player_facing() {
        // 玩家面向北（角色模型正面是本地 +Z，見 update_character_rotation）；
        // 受傷指示器：y 負的亮上緣、x 正的亮右緣
        let player = Transform::from_rotation(Quat::from_rotation_y(PI));
        let front = screen_direction(&player, Vec3::new(0.0, 0.0, -10.0)).unwrap();
        assert!(front.distance(Vec2::NEG_Y) < 1e-4, "正前方 {front}");
        let right = screen_direction(&player, Vec3::new(10.0, 0.0, 0.0)).unwrap();
        assert!(right.distance(Vec2::X) < 1e-4, "右邊 {right}");
    }

    #[test]
    fn the_death_event_says_whether_the_killing_shot_was_a_headshot() {
        // 爆頭擊殺鏡頭看死亡事件上的旗標：致命的那一槍是不是爆頭要帶過去
        for is_headshot in [true, false] {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .add_message::<DamageEvent>()
                .add_message::<DeathEvent>()
                .add_message::<ArmorBreakEvent>()
                .init_resource::<AudioManager>()
                .init_resource::<NotificationQueue>()
                .init_resource::<CombatState>()
                .init_resource::<DamageIndicatorState>()
                .init_resource::<FloatingDamageTracker>()
                .init_resource::<BlockState>()
                .add_systems(Update, damage_system);
            let target = app
                .world_mut()
                .spawn((Health::new(10.0), Transform::default()))
                .id();
            app.world_mut().write_message(
                DamageEvent::new(target, 50.0, DamageSource::Bullet).with_headshot(is_headshot),
            );
            app.update();
            let deaths: Vec<bool> = app
                .world_mut()
                .resource_mut::<Messages<DeathEvent>>()
                .drain()
                .map(|death| death.is_headshot)
                .collect();
            assert_eq!(deaths, [is_headshot]);
        }
    }

    #[test]
    fn a_target_dies_only_once_when_two_shots_hit_it_in_the_same_frame() {
        // 霰彈槍一槍好幾顆彈丸：第一顆打死之後，同一幀其他彈丸打到屍體不再算一次死亡
        // （不然會掉兩份錢、連殺多算一次；後面那顆打到頭也不會變成爆頭擊殺）
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<DamageEvent>()
            .add_message::<DeathEvent>()
            .add_message::<ArmorBreakEvent>()
            .init_resource::<AudioManager>()
            .init_resource::<NotificationQueue>()
            .init_resource::<CombatState>()
            .init_resource::<DamageIndicatorState>()
            .init_resource::<FloatingDamageTracker>()
            .init_resource::<BlockState>()
            .add_systems(Update, damage_system);
        let target = app
            .world_mut()
            .spawn((Health::new(10.0), Transform::default()))
            .id();
        app.world_mut()
            .write_message(DamageEvent::new(target, 50.0, DamageSource::Bullet));
        app.world_mut().write_message(
            DamageEvent::new(target, 50.0, DamageSource::Bullet).with_headshot(true),
        );
        app.update();
        let deaths: Vec<bool> = app
            .world_mut()
            .resource_mut::<Messages<DeathEvent>>()
            .drain()
            .map(|death| death.is_headshot)
            .collect();
        assert_eq!(deaths, [false]);
    }
}
