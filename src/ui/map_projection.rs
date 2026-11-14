//! 世界座標 → 小地圖／大地圖 UI 座標的投影（全遊戲只有這一份）

use bevy::prelude::*;

use crate::world::MapBounds;

/// 投影參數：每公尺幾 px、世界原點落在 UI 的哪裡
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MapProjection {
    pub scale: f32,
    pub offset: Vec2,
}

/// 小地圖內容的大小（px）
pub(crate) const MINIMAP_SIZE: Vec2 = Vec2::new(300.0, 300.0);

/// 大地圖內容的大小（px）
pub(crate) const FULLMAP_SIZE: Vec2 = Vec2::new(1200.0, 800.0);

/// 小地圖每公尺最多幾 px（地圖很小時不會放得太大）
const MINIMAP_MAX_SCALE: f32 = 0.9;

/// 大地圖每公尺最多幾 px
const FULLMAP_MAX_SCALE: f32 = 2.0;

/// 小地圖：整個可活動範圍縮進 300 × 300 px、置中
pub(crate) fn minimap_projection(bounds: &MapBounds) -> MapProjection {
    MapProjection::fit(bounds, MINIMAP_SIZE, MINIMAP_MAX_SCALE)
}

/// 大地圖：整個可活動範圍放進 1200 × 800 px、置中
pub(crate) fn fullmap_projection(bounds: &MapBounds) -> MapProjection {
    MapProjection::fit(bounds, FULLMAP_SIZE, FULLMAP_MAX_SCALE)
}

impl MapProjection {
    /// 把整個可活動範圍放進 size 大小的畫面並置中；每公尺最多 max_scale px
    pub(crate) fn fit(bounds: &MapBounds, size: Vec2, max_scale: f32) -> Self {
        let extent = Vec2::new(bounds.max_x - bounds.min_x, bounds.max_z - bounds.min_z);
        let center = Vec2::new(
            f32::midpoint(bounds.min_x, bounds.max_x),
            f32::midpoint(bounds.min_z, bounds.max_z),
        );
        let scale = (size.x / extent.x).min(size.y / extent.y).min(max_scale);
        Self {
            scale,
            offset: size / 2.0 - center * scale,
        }
    }

    /// 世界 (x, z) → UI 座標（x 往右、y 往下）：北（−Z）在上、東（+X）在右
    pub(crate) fn project(self, x: f32, z: f32) -> Vec2 {
        Vec2::new(
            x * self.scale + self.offset.x,
            z * self.scale + self.offset.y,
        )
    }

    /// 世界長度 → UI 長度
    pub(crate) fn length(self, meters: f32) -> f32 {
        meters * self.scale
    }
}

/// 世界的水平方向 → UI 上的順時針旋轉（`UiTransform` 的 rotation）：北（−Z）朝上為 0、東（+X）朝右為 90°
pub(crate) fn heading(direction: Vec3) -> Rot2 {
    Rot2::radians(direction.x.atan2(-direction.z))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 西門町的可活動範圍
    fn ximending() -> MapBounds {
        crate::world::ximending_layout().bounds
    }

    fn projections() -> [MapProjection; 2] {
        [
            minimap_projection(&ximending()),
            fullmap_projection(&ximending()),
        ]
    }

    #[test]
    fn whole_map_fits_inside_both_maps() {
        let b = ximending();
        for (proj, size) in projections().into_iter().zip([MINIMAP_SIZE, FULLMAP_SIZE]) {
            let top_left = proj.project(b.min_x, b.min_z);
            let bottom_right = proj.project(b.max_x, b.max_z);
            assert!(top_left.x >= 0.0 && top_left.y >= 0.0, "{top_left}");
            assert!(
                bottom_right.x <= size.x && bottom_right.y <= size.y,
                "{bottom_right}"
            );
        }
    }

    #[test]
    fn map_center_projects_to_the_middle() {
        let b = ximending();
        let (x, z) = (
            f32::midpoint(b.min_x, b.max_x),
            f32::midpoint(b.min_z, b.max_z),
        );
        for (proj, size) in projections().into_iter().zip([MINIMAP_SIZE, FULLMAP_SIZE]) {
            assert!(proj.project(x, z).distance(size / 2.0) < 1e-3);
        }
    }

    #[test]
    fn fit_fills_the_tighter_axis() {
        // 寬 400 m、高 100 m 放進 300 × 300：橫向剛好填滿，縱向留白
        let bounds = MapBounds {
            min_x: -100.0,
            max_x: 300.0,
            min_z: 0.0,
            max_z: 100.0,
        };
        let proj = MapProjection::fit(&bounds, Vec2::new(300.0, 300.0), 10.0);
        assert!((proj.scale - 0.75).abs() < 1e-6);
        assert!((proj.project(-100.0, 0.0).x - 0.0).abs() < 1e-3);
        assert!((proj.project(300.0, 100.0).x - 300.0).abs() < 1e-3);
        // 寬 100 m、高 400 m 的直長地圖：換成縱向剛好填滿
        let tall = MapBounds {
            min_x: 0.0,
            max_x: 100.0,
            min_z: -100.0,
            max_z: 300.0,
        };
        let proj = MapProjection::fit(&tall, Vec2::new(300.0, 300.0), 10.0);
        assert!((proj.scale - 0.75).abs() < 1e-6);
        assert!((proj.project(0.0, -100.0).y - 0.0).abs() < 1e-3);
        assert!((proj.project(100.0, 300.0).y - 300.0).abs() < 1e-3);
    }

    #[test]
    fn fit_never_exceeds_the_max_scale() {
        // 很小的地圖不放大超過上限
        let bounds = MapBounds {
            min_x: -10.0,
            max_x: 10.0,
            min_z: -10.0,
            max_z: 10.0,
        };
        let proj = MapProjection::fit(&bounds, Vec2::new(300.0, 300.0), 0.9);
        assert!((proj.scale - 0.9).abs() < 1e-6);
    }

    #[test]
    fn north_is_up() {
        // 北邊（Z 較小）要畫在南邊上方：UI 的 y 越小越上面
        for proj in projections() {
            assert!(proj.project(0.0, -80.0).y < proj.project(0.0, 50.0).y);
        }
    }

    #[test]
    fn heading_points_where_projection_moves() {
        // 往 direction 走一步，標記在 UI 上的位移方向＝預設朝上的箭頭轉 heading 之後的方向
        let proj = minimap_projection(&ximending());
        let from = Vec3::new(20.0, 0.0, -7.0);
        for direction in [Vec3::NEG_Z, Vec3::X, Vec3::new(-3.0, 0.0, 4.0)] {
            let to = from + direction;
            let moved = (proj.project(to.x, to.z) - proj.project(from.x, from.z)).normalize();
            let arrow = heading(direction) * Vec2::NEG_Y;
            assert!(
                arrow.distance(moved) < 1e-4,
                "direction={direction} arrow={arrow} moved={moved}"
            );
        }
    }

    #[test]
    fn small_maps_are_not_blown_up_past_the_scale_cap() {
        // 400 × 300 m 放進大地圖的 1200 × 800：照比例可以到 2.67 px/m，上限把它壓在 2
        let bounds = MapBounds {
            min_x: 0.0,
            max_x: 400.0,
            min_z: 0.0,
            max_z: 300.0,
        };
        assert!((fullmap_projection(&bounds).scale - 2.0).abs() < 1e-6);
        // 100 × 100 m 放進小地圖的 300 × 300：照比例可以到 3 px/m，上限 0.9
        let tiny = MapBounds {
            min_x: 0.0,
            max_x: 100.0,
            min_z: 0.0,
            max_z: 100.0,
        };
        assert!((minimap_projection(&tiny).scale - 0.9).abs() < 1e-6);
    }

    #[test]
    fn lengths_scale_with_projection() {
        // 600 × 300 m 的地圖：小地圖被寬度卡在 0.5 px/m，大地圖被寬度卡在 2 px/m
        let bounds = MapBounds {
            min_x: -400.0,
            max_x: 200.0,
            min_z: -200.0,
            max_z: 100.0,
        };
        assert!((minimap_projection(&bounds).length(10.0) - 5.0).abs() < 1e-5);
        assert!((fullmap_projection(&bounds).length(10.0) - 20.0).abs() < 1e-5);
    }
}
