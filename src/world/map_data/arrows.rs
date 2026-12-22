//! 車道上的轉向箭頭：車道段接到路口的那一端，照車道網的連接線畫直行、右轉、左轉

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use super::lane_paths::right_of;
use super::lanes::{LaneNetwork, Turn};
use super::placement::Side;

/// 箭頭從尾端到最前面的長度（公尺）
pub const ARROW_LENGTH: f32 = 5.0;

/// 箭頭最前面離停止線多遠（公尺）
const ARROW_SETBACK: f32 = 5.0;

/// 箭桿的寬度（公尺）
const SHAFT_WIDTH: f32 = 0.15;

/// 箭尖三角形：長、底邊的一半
const STRAIGHT_HEAD: (f32, f32) = (1.4, 0.3);
const TURN_HEAD: (f32, f32) = (0.55, 0.45);

/// 轉彎的箭桿中線的圓弧半徑
const BEND_RADIUS: f32 = 0.55;

/// 轉彎的箭桿用幾段折線畫圓弧
const BEND_STEPS: u8 = 6;

/// 箭頭指哪幾個方向
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArrowKind {
    pub straight: bool,
    pub right: bool,
    pub left: bool,
}

/// 路上的一個箭頭
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneArrow {
    /// 最前面的中央，在車道中線上
    pub tip: Vec2,
    pub heading: Side,
    pub kind: ArrowKind,
}

impl LaneArrow {
    /// 箭頭自己的座標（x 往右手邊、y 往前，原點在尾端中央）換成平面座標
    pub fn place(&self, p: Vec2) -> Vec2 {
        let forward = self.heading.outward();
        self.tip + forward * (p.y - ARROW_LENGTH) + right_of(forward) * p.x
    }
}

impl LaneNetwork {
    /// 整張圖的箭頭：接到路口的每一條車道段一個。迴轉不畫；只能迴轉的那一線沒有箭頭
    pub fn arrows(&self) -> Vec<LaneArrow> {
        self.strips
            .iter()
            .enumerate()
            .filter(|(_, strip)| strip.junction.is_some())
            .filter_map(|(i, strip)| {
                let leads = |turn| {
                    self.links
                        .iter()
                        .any(|l| l.from == i && l.marked && l.turn == turn)
                };
                let kind = ArrowKind {
                    straight: leads(Turn::Straight),
                    right: leads(Turn::Right),
                    left: leads(Turn::Left),
                };
                (kind.straight || kind.right || kind.left).then(|| LaneArrow {
                    tip: strip.path.at(strip.path.length() - ARROW_SETBACK).pos,
                    heading: strip.heading,
                    kind,
                })
            })
            .collect()
    }
}

impl ArrowKind {
    /// 箭頭的形狀，切成三角形（從上往下看逆時針）。x 往右手邊、y 往前，原點在尾端中央
    pub fn triangles(self) -> Vec<[Vec2; 3]> {
        let mut shape = Vec::new();
        // 箭桿轉彎的地方：有直行的從中段岔出去，只有轉彎的在最前面
        let bend = if self.straight {
            let neck = ARROW_LENGTH - STRAIGHT_HEAD.0;
            quad(&mut shape, SHAFT_WIDTH, Vec2::ZERO, Vec2::new(0.0, neck));
            let (_, half) = STRAIGHT_HEAD;
            shape.push([
                Vec2::new(-half, neck),
                Vec2::new(half, neck),
                Vec2::new(0.0, ARROW_LENGTH),
            ]);
            1.2
        } else {
            let bend = ARROW_LENGTH - TURN_HEAD.1 - BEND_RADIUS;
            quad(&mut shape, SHAFT_WIDTH, Vec2::ZERO, Vec2::new(0.0, bend));
            bend
        };
        for (wanted, side) in [(self.right, 1.0), (self.left, -1.0)] {
            if wanted {
                branch(&mut shape, bend, side);
            }
        }
        shape
    }
}

/// 往旁邊（右是 1、左是 −1）彎出去的一枝：從箭桿的 y = from 開始轉四分之一圈，接箭尖
fn branch(shape: &mut Vec<[Vec2; 3]>, from: f32, side: f32) {
    let along = |k: u8| {
        let (sin, cos) = (FRAC_PI_2 * f32::from(k) / f32::from(BEND_STEPS)).sin_cos();
        Vec2::new(side * BEND_RADIUS * (1.0 - cos), from + BEND_RADIUS * sin)
    };
    for k in 0..BEND_STEPS {
        quad(shape, SHAFT_WIDTH, along(k), along(k + 1));
    }
    let neck = along(BEND_STEPS);
    let (length, half) = TURN_HEAD;
    let mut head = [
        neck - Vec2::Y * half,
        neck + Vec2::X * side * length,
        neck + Vec2::Y * half,
    ];
    if side < 0.0 {
        head.swap(0, 2);
    }
    shape.push(head);
}

/// 從 a 到 b、寬 width 的長條
fn quad(shape: &mut Vec<[Vec2; 3]>, width: f32, a: Vec2, b: Vec2) {
    // perp 是往左手邊轉 90 度
    let side = (b - a).normalize_or_zero().perp() * width / 2.0;
    let (al, ar, bl, br) = (a + side, a - side, b + side, b - side);
    shape.push([ar, br, bl]);
    shape.push([ar, bl, al]);
}
