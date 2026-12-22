//! 通緝等級 HUD 顯示

use bevy::prelude::*;

#[allow(clippy::wildcard_imports)]
use super::super::components::*;
#[allow(clippy::wildcard_imports)]
use super::super::events::*;

// ============================================================================
// HUD 輔助函數
// ============================================================================

/// 一顆星平常的邊長（px）
const STAR_SIZE: f32 = 24.0;
/// 亮著的星忽大忽小的幅度（倍率）
const STAR_PULSE: f32 = 0.1;
/// 剛亮起來閃的那半秒，一開始多放大的倍率
const STAR_FLASH: f32 = 0.2;
/// 一顆星最大的邊長
const STAR_MAX_SIZE: f32 = STAR_SIZE * (1.0 + STAR_PULSE + STAR_FLASH);

/// 五顆星排成一列，放在小地圖左邊那一欄的最上面
fn create_wanted_hud(commands: &mut Commands, wanted_stars: u8) {
    let hud_entity = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(crate::ui::MINIMAP_SIDE_RIGHT),
                top: Val::Px(crate::ui::WANTED_STARS_TOP),
                // 留最大那顆星的高度：星忽大忽小時這一列佔的高度不變
                height: Val::Px(STAR_MAX_SIZE),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(5.0),
                ..default()
            },
            WantedHud,
        ))
        .id();

    for i in 0..5u8 {
        let initial_color = if i < wanted_stars {
            Color::srgb(1.0, 0.8, 0.0)
        } else {
            Color::srgba(0.3, 0.3, 0.3, 0.5)
        };

        let mut star = WantedStar::new(i);
        if i < wanted_stars {
            star.trigger_gain();
        }

        let star_entity = commands
            .spawn((
                Node {
                    width: Val::Px(STAR_SIZE),
                    height: Val::Px(STAR_SIZE),
                    ..default()
                },
                BackgroundColor(initial_color),
                star,
            ))
            .id();

        commands.entity(hud_entity).add_child(star_entity);
    }
}

fn calc_star_color(star: &WantedStar, wanted: &WantedLevel, time: f32) -> Color {
    let flash_boost = if star.flash_timer > 0.0 {
        let flash_progress = star.flash_timer / 0.5;
        (flash_progress * 10.0).sin().abs()
    } else {
        0.0
    };

    let gain_alpha = if star.is_gaining {
        star.gain_progress
    } else {
        1.0
    };

    if star.index < wanted.stars {
        let pulse = ((time * 3.0 + star.scale_phase).sin() * 0.2 + 0.8) * gain_alpha;

        if star.flash_timer > 0.0 {
            Color::srgb(1.0, 0.9 + flash_boost * 0.1, 0.7 + flash_boost * 0.3)
        } else if wanted.player_visible {
            Color::srgb(1.0, pulse * 0.3, 0.0)
        } else {
            Color::srgb(1.0, pulse, 0.0)
        }
    } else {
        Color::srgba(0.3, 0.3, 0.3, 0.5)
    }
}

fn calc_star_scale(star: &WantedStar, wanted: &WantedLevel, time: f32) -> f32 {
    if star.index < wanted.stars {
        let pulse = (time * 2.0 + star.scale_phase).sin() * STAR_PULSE;
        let flash_scale = if star.flash_timer > 0.0 {
            STAR_FLASH * (star.flash_timer / 0.5)
        } else {
            0.0
        };
        let gain_scale = if star.is_gaining {
            star.gain_progress
        } else {
            1.0
        };
        (1.0 + pulse + flash_scale) * gain_scale
    } else {
        1.0
    }
}

// ============================================================================
// 系統
// ============================================================================

/// 更新通緝等級 HUD
pub fn update_wanted_hud(
    mut commands: Commands,
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    hud_query: Query<Entity, With<WantedHud>>,
    mut star_query: Query<(Entity, &mut WantedStar, &mut Node)>,
) {
    let t = time.elapsed_secs();
    let dt = time.delta_secs();

    if hud_query.is_empty() && wanted.stars > 0 {
        create_wanted_hud(&mut commands, wanted.stars);
    }

    for (entity, mut star, mut node) in &mut star_query {
        if star.flash_timer > 0.0 {
            star.flash_timer -= dt;
        }

        if star.is_gaining {
            star.gain_progress += dt * 3.0;
            if star.gain_progress >= 1.0 {
                star.gain_progress = 1.0;
                star.is_gaining = false;
            }
        }

        let color = calc_star_color(&star, &wanted, t);
        let scale = calc_star_scale(&star, &wanted, t);

        node.width = Val::Px(STAR_SIZE * scale);
        node.height = Val::Px(STAR_SIZE * scale);

        commands.entity(entity).insert(BackgroundColor(color));
    }

    if wanted.stars == 0 {
        for entity in &hud_query {
            commands.entity(entity).despawn();
        }
    }
}

/// 通緝等級變化動畫系統
pub fn wanted_level_change_animation(
    mut level_changed: MessageReader<WantedLevelChanged>,
    mut star_query: Query<&mut WantedStar>,
) {
    for event in level_changed.read() {
        if event.new_stars > event.old_stars {
            for mut star in &mut star_query {
                if star.index >= event.old_stars && star.index < event.new_stars {
                    star.trigger_gain();
                }
            }
        }
    }
}
