//! 車開的路徑：直線與圓弧首尾相接，查某個沿路距離的位置、朝向、曲率，把平面上的點投影成沿路距離與橫向偏差。
//! 平面座標的 x 是世界 X、y 是世界 Z；橫向以右手邊為正，曲率以右轉為正

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

/// 路徑上的一點
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPoint {
    pub pos: Vec2,
    /// 行進方向（單位向量）
    pub heading: Vec2,
    /// 半徑的倒數，右轉是正的、左轉是負的、直線是 0
    pub curvature: f32,
}

/// 橫移比這個小就當成直線
const STRAIGHT_TOLERANCE: f32 = 1e-3;

/// 路徑的一段：曲率是 0 的是直線，不是 0 的是圓弧（右轉是正的），最多四分之一圈
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    from: Vec2,
    /// 這一段開頭的行進方向（單位向量）
    heading: Vec2,
    length: f32,
    curvature: f32,
}

impl Piece {
    /// 圓弧的圓心
    fn center(&self) -> Vec2 {
        self.from + right_of(self.heading) / self.curvature
    }

    fn at(&self, s: f32) -> PathPoint {
        if self.curvature == 0.0 {
            return PathPoint {
                pos: self.from + self.heading * s,
                heading: self.heading,
                curvature: 0.0,
            };
        }
        // x 往 y（東往南）轉的角度變大，就是右轉
        let heading = Vec2::from_angle(s * self.curvature).rotate(self.heading);
        PathPoint {
            pos: self.center() - right_of(heading) / self.curvature,
            heading,
            curvature: self.curvature,
        }
    }

    /// p 沿這一段的距離（不限制在這一段之內）與橫向偏差
    fn project(&self, p: Vec2) -> (f32, f32) {
        if self.curvature == 0.0 {
            let offset = p - self.from;
            return (offset.dot(self.heading), offset.dot(right_of(self.heading)));
        }
        let center = self.center();
        let (start, here) = (self.from - center, p - center);
        let along = start.perp_dot(here).atan2(start.dot(here)) / self.curvature;
        let radius = 1.0 / self.curvature.abs();
        (along, self.curvature.signum() * (radius - here.length()))
    }
}

/// 行進方向的右手邊（單位向量）：往北開時是東
pub fn right_of(heading: Vec2) -> Vec2 {
    Vec2::new(-heading.y, heading.x)
}

/// 直線與圓弧接成的路徑。第一段與最後一段是直線（長度可以是 0），投影時往兩端延伸
#[derive(Debug, Clone, PartialEq)]
pub struct LanePath {
    pieces: Vec<Piece>,
    length: f32,
}

impl LanePath {
    /// 從 from 沿 heading 開始，依序接上每一段（長度, 曲率）
    fn chain(from: Vec2, heading: Vec2, parts: &[(f32, f32)]) -> Self {
        let mut pieces = Vec::with_capacity(parts.len());
        let mut next = PathPoint {
            pos: from,
            heading,
            curvature: 0.0,
        };
        let mut total = 0.0;
        for &(length, curvature) in parts {
            let piece = Piece {
                from: next.pos,
                heading: next.heading,
                length,
                curvature,
            };
            next = piece.at(length);
            total += length;
            pieces.push(piece);
        }
        Self {
            pieces,
            length: total,
        }
    }

    /// 從 from 直直開到 to
    pub fn line(from: Vec2, to: Vec2) -> Self {
        let offset = to - from;
        Self::chain(from, offset.normalize_or_zero(), &[(offset.length(), 0.0)])
    }

    /// 從 from 沿 heading 開，用 radius 的四分之一圓轉成 out 的方向（和 heading 垂直），開到 to
    pub fn turn(from: Vec2, heading: Vec2, to: Vec2, out: Vec2, radius: f32) -> Self {
        let offset = to - from;
        let curvature = right_of(heading).dot(out).signum() / radius;
        Self::chain(
            from,
            heading,
            &[
                ((offset.dot(heading) - radius).max(0.0), 0.0),
                (radius * FRAC_PI_2, curvature),
                ((offset.dot(out) - radius).max(0.0), 0.0),
            ],
        )
    }

    /// 從 from 沿 heading 先直行 ahead，再迴轉回到 to（在 from 的正左或正右方）：
    /// 兩個四分之一圓，半徑 radius（最多是間距的一半），中間不夠的直直橫越
    pub fn u_turn(from: Vec2, heading: Vec2, to: Vec2, ahead: f32, radius: f32) -> Self {
        let across = right_of(heading).dot(to - from);
        let radius = radius.min(across.abs() / 2.0);
        let quarter = (radius * FRAC_PI_2, across.signum() / radius);
        Self::chain(
            from,
            heading,
            &[
                (ahead, 0.0),
                quarter,
                (across.abs() - 2.0 * radius, 0.0),
                quarter,
                (ahead, 0.0),
            ],
        )
    }

    /// 從 from 沿 heading 開到 to，途中往旁邊移：兩段反向的圓弧，頭尾都朝 heading。沒有橫移時是直線
    pub fn shift(from: Vec2, heading: Vec2, to: Vec2) -> Self {
        let offset = to - from;
        let (along, across) = (offset.dot(heading), offset.dot(right_of(heading)));
        if across.abs() < STRAIGHT_TOLERANCE {
            return Self::chain(from, heading, &[(along, 0.0)]);
        }
        let radius = (along * along + across * across) / (4.0 * across.abs());
        let length = radius * 2.0 * (across.abs() / along).atan();
        let curvature = across.signum() / radius;
        Self::chain(
            from,
            heading,
            &[
                (0.0, 0.0),
                (length, curvature),
                (length, -curvature),
                (0.0, 0.0),
            ],
        )
    }

    pub fn length(&self) -> f32 {
        self.length
    }

    /// 沿路 s 公尺的地方；s 在路徑外時沿兩端的直線延伸
    pub fn at(&self, s: f32) -> PathPoint {
        let mut left = s;
        let last = self.pieces.len() - 1;
        for piece in &self.pieces[..last] {
            if left < piece.length {
                return piece.at(left);
            }
            left -= piece.length;
        }
        self.pieces[last].at(left)
    }

    /// p 投影到路徑上最近的地方：（沿路距離, 橫向偏差）。還沒到起點時距離是負的，過了終點時比全長大
    pub fn project(&self, p: Vec2) -> (f32, f32) {
        let last = self.pieces.len() - 1;
        let mut start = 0.0;
        let mut best = (f32::INFINITY, 0.0, 0.0);
        for (i, piece) in self.pieces.iter().enumerate() {
            let (along, lateral) = piece.project(p);
            let lo = if i == 0 { f32::NEG_INFINITY } else { 0.0 };
            let hi = if i == last {
                f32::INFINITY
            } else {
                piece.length
            };
            let along = along.clamp(lo, hi);
            let distance = piece.at(along).pos.distance_squared(p);
            if distance < best.0 {
                best = (distance, start + along, lateral);
            }
            start += piece.length;
        }
        (best.1, best.2)
    }

    /// 每一段圓弧：（起點的沿路距離, 終點的沿路距離, 半徑）
    pub fn curves(&self) -> impl Iterator<Item = (f32, f32, f32)> + '_ {
        let mut start = 0.0;
        self.pieces.iter().filter_map(move |piece| {
            let from = start;
            start += piece.length;
            (piece.curvature != 0.0).then(|| (from, start, 1.0 / piece.curvature.abs()))
        })
    }
}
