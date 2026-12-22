//! NPC 車接下來要開的路：從現在的位置起，把車道段、連接線（或換車道的橫移）接成一條，
//! 車速、停止線、障礙都用「沿這條路再走多遠」來問

use bevy::prelude::*;

use crate::world::{LaneNetwork, LanePath, LaneStop, PathPoint, Turn};

/// 車現在沿著哪裡開
#[derive(Debug, Clone, PartialEq)]
pub enum Track {
    /// `LaneNetwork::strips` 的索引
    Strip(usize),
    /// `LaneNetwork::links` 的索引
    Link(usize),
    /// 正在換到第 to 條車道段
    Change { to: usize, path: LanePath },
}

impl Track {
    pub(super) fn path<'a>(&'a self, lanes: &'a LaneNetwork) -> &'a LanePath {
        match self {
            Self::Strip(i) => &lanes.strips[*i].path,
            Self::Link(i) => &lanes.links[*i].path,
            Self::Change { path, .. } => path,
        }
    }

    /// 開完這一段接下去的那一段，和從它的哪裡開始；wish 是每一條車道段到底想做的轉向。沒有路了是 None
    pub(super) fn next(
        &self,
        lanes: &LaneNetwork,
        wish: impl Fn(usize) -> Option<Turn>,
    ) -> Option<(Track, f32)> {
        match self {
            Self::Strip(i) => lanes.next_link(*i, wish(*i)).map(|l| (Self::Link(l), 0.0)),
            Self::Link(i) => Some((Self::Strip(lanes.links[*i].to), 0.0)),
            Self::Change { to, path } => {
                let end = path.at(path.length()).pos;
                Some((Self::Strip(*to), lanes.strips[*to].path.project(end).0))
            }
        }
    }
}

/// 前方的路的一截
#[derive(Debug)]
struct Leg<'a> {
    path: &'a LanePath,
    /// 是車道段的話，它的索引
    strip: Option<usize>,
    /// 從這一截路徑的哪裡開始
    start: f32,
    /// 開始的地方離車身中心多遠
    ahead: f32,
}

/// 前方的路：距離都從車身中心算起
#[derive(Debug)]
pub(super) struct Ahead<'a> {
    legs: Vec<Leg<'a>>,
    lanes: &'a LaneNetwork,
    /// 路在這麼遠的地方就沒有了
    pub end: Option<f32>,
}

impl<'a> Ahead<'a> {
    /// 車在 track 上沿路 along 的地方，往前看至少 sight 公尺
    pub fn new(
        lanes: &'a LaneNetwork,
        track: &'a Track,
        along: f32,
        wish: impl Fn(usize) -> Option<Turn>,
        sight: f32,
    ) -> Self {
        let mut legs = vec![Leg {
            path: track.path(lanes),
            strip: match track {
                Track::Strip(i) => Some(*i),
                _ => None,
            },
            start: along,
            ahead: 0.0,
        }];
        let mut reach = track.path(lanes).length() - along;
        let mut end = None;
        let mut next = track.next(lanes, &wish);
        while reach < sight {
            // 接下去的只會是車道段與連接線，路徑都在車道網裡
            let (path, strip, start, after) = match &next {
                Some((here @ Track::Strip(i), start)) => (
                    &lanes.strips[*i].path,
                    Some(*i),
                    *start,
                    here.next(lanes, &wish),
                ),
                Some((here @ Track::Link(i), start)) => {
                    (&lanes.links[*i].path, None, *start, here.next(lanes, &wish))
                }
                _ => {
                    end = Some(reach);
                    break;
                }
            };
            legs.push(Leg {
                path,
                strip,
                start,
                ahead: reach,
            });
            reach += path.length() - start;
            next = after;
        }
        Self { legs, lanes, end }
    }

    /// 再走 distance 公尺的地方
    pub fn at(&self, distance: f32) -> PathPoint {
        let leg = self
            .legs
            .iter()
            .rev()
            .find(|leg| leg.ahead <= distance)
            .unwrap_or(&self.legs[0]);
        leg.path.at(leg.start + distance - leg.ahead)
    }

    /// 還沒開完的每一段圓弧：（到起點的距離、已經在裡面是負的, 半徑）
    pub fn curves(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.legs.iter().flat_map(|leg| {
            leg.path
                .curves()
                .filter(|(_, to, _)| *to > leg.start)
                .map(|(from, _, radius)| (leg.ahead + from - leg.start, radius))
        })
    }

    /// 前方車道段上的停止線，由近到遠：（離車身中心多遠、開過的是負的, 停止線）。
    /// 只有現在這條車道段上會有開過的
    pub fn stops(&self) -> impl Iterator<Item = (f32, LaneStop)> + '_ {
        self.legs.iter().enumerate().flat_map(|(k, leg)| {
            let strip = leg.strip.map(|i| &self.lanes.strips[i]);
            strip
                .into_iter()
                .flat_map(|strip| strip.stops.iter())
                .filter(move |stop| k == 0 || stop.at >= leg.start)
                .map(|stop| (leg.ahead + stop.at - leg.start, *stop))
        })
    }
}

#[cfg(test)]
#[path = "npc_ahead_tests.rs"]
mod tests;
