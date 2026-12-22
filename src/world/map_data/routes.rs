//! NPC 車路線：資料檔的起點與一串轉向，沿車道網走一圈，記下每一條車道段到了路口要往哪轉

use super::file::RouteSpec;
use super::lanes::{LaneLink, LaneNetwork, Turn};
use super::layout::{MapError, MapLayout};

/// NPC 車路線
#[derive(Debug, Clone, PartialEq)]
pub struct NpcRoute {
    pub name: String,
    /// 起點的車道段：做得到第一個轉向的那一線
    pub start: usize,
    /// 每一條車道段開到底要做的轉向（同一截的每一線都記）；不在路線上的是 None
    turns: Vec<Option<Turn>>,
}

impl NpcRoute {
    /// 開在第 strip 條車道段上時，到底要做的轉向；不在路線上是 None
    pub fn turn_at(&self, strip: usize) -> Option<Turn> {
        self.turns.get(strip).copied().flatten()
    }
}

impl Turn {
    /// 轉向的名字（錯誤訊息用）
    fn label(self) -> &'static str {
        match self {
            Turn::Straight => "直行",
            Turn::Right => "右轉",
            Turn::Left => "左轉",
            Turn::Back => "迴轉",
        }
    }
}

impl LaneNetwork {
    /// 開到第 strip 條車道段的底、想做 wish 這個轉向時，接下去走哪一條連接線：做得到就做（畫箭頭的優先，
    /// 其次是並排跟著轉的）。做不到、或沒有想去哪裡時，走走得通的，直行優先。回傳 `links` 的索引
    pub fn next_link(&self, strip: usize, wish: Option<Turn>) -> Option<usize> {
        (0..self.links.len())
            .filter(|&i| self.links[i].from == strip)
            .min_by_key(|&i| {
                let l = &self.links[i];
                (
                    Some(l.turn) != wish,
                    !self.strips[l.to].open,
                    l.turn != Turn::Straight,
                    !l.marked,
                )
            })
    }

    /// 第 strip 條車道段要做 turn 時該往哪一條相鄰的車道段換；這一線自己就能轉，
    /// 或旁邊也沒有能轉的，是 None
    pub fn lane_toward(&self, strip: usize, turn: Turn) -> Option<usize> {
        let can = |i: usize| self.marked_link(i, turn).is_some();
        if can(strip) {
            return None;
        }
        let here = &self.strips[strip];
        let left = std::iter::successors(here.left, |&j| self.strips[j].left);
        let right = std::iter::successors(here.right, |&j| self.strips[j].right);
        let (left, right) = (left.enumerate(), right.enumerate());
        let nearest_left = left.filter(|&(_, j)| can(j)).map(|(n, _)| n).next();
        let nearest_right = right.filter(|&(_, j)| can(j)).map(|(n, _)| n).next();
        match (nearest_left, nearest_right) {
            (Some(l), Some(r)) if l < r => here.left,
            (Some(_), None) => here.left,
            (_, Some(_)) => here.right,
            (None, None) => None,
        }
    }

    /// 從第 strip 條車道段做 turn、照規則接的那條連接線
    fn marked_link(&self, strip: usize, turn: Turn) -> Option<&LaneLink> {
        self.links
            .iter()
            .find(|l| l.from == strip && l.turn == turn && l.marked)
    }

    /// 從第 strip 條車道段那一截（可以換車道）做 turn，接到哪一條車道段
    fn follow(&self, strip: usize, turn: Turn) -> Option<usize> {
        self.abreast(strip)
            .find_map(|i| self.marked_link(i, turn))
            .map(|l| l.to)
    }
}

impl MapLayout {
    /// 依名稱取 NPC 路線（名稱寫在程式裡，打錯字時在這裡 panic）
    pub fn route(&self, name: &str) -> &NpcRoute {
        self.routes
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("地圖沒有「{name}」這條 NPC 路線"))
    }

    /// 每一條路線沿車道網走一圈；走不下去的每一筆都報錯
    pub(super) fn resolve_routes(
        &self,
        specs: &[RouteSpec],
        errors: &mut Vec<MapError>,
    ) -> Vec<NpcRoute> {
        let mut routes = Vec::new();
        for (i, spec) in specs.iter().enumerate() {
            // route() 只回傳第一條同名路線，後面同名的永遠拿不到
            if let Some(first) = specs[..i].iter().position(|s| s.name == spec.name) {
                errors.push(MapError(format!(
                    "NPC 路線 #{i}「{}」：和 #{first} 同名",
                    spec.name
                )));
            }
            match self.resolve_route(spec) {
                Ok(route) => routes.push(route),
                Err(reason) => {
                    errors.push(MapError(format!("NPC 路線 #{i}「{}」{reason}", spec.name)));
                }
            }
        }
        routes
    }

    fn resolve_route(&self, spec: &RouteSpec) -> Result<NpcRoute, String> {
        let lanes = &self.lanes;
        let known = |street: &str| {
            self.find_street(street)
                .map(|_| ())
                .ok_or_else(|| format!("：沒有「{street}」這條路"))
        };
        known(&spec.start.street)?;
        let Some(first) = spec.turns.first() else {
            return Err("：至少要一個轉向".to_string());
        };
        let step = |k: usize| {
            let turn = &spec.turns[k];
            format!("轉向 #{k}（「{}」口{}）", turn.at, turn.turn.label())
        };
        // 這一截開到的路口有沒有 street 這條路
        let reaches = |strip: usize, street: &str| {
            lanes.strips[strip]
                .junction
                .is_some_and(|j| lanes.junctions[j].iter().any(|s| s == street))
        };
        known(&first.at).map_err(|e| step(0) + &e)?;
        let start = (0..lanes.strips.len())
            .filter(|&i| {
                let strip = &lanes.strips[i];
                self.segments[strip.segment].street == spec.start.street
                    && strip.heading == spec.start.heading
                    && reaches(i, &first.at)
            })
            // 做得到第一個轉向的那一線排前面
            .min_by_key(|&i| lanes.marked_link(i, first.turn).is_none())
            .ok_or_else(|| {
                format!(
                    "{}：「{}」沒有往{}、開到這個路口的車道",
                    step(0),
                    spec.start.street,
                    spec.start.heading.label()
                )
            })?;

        let mut turns: Vec<Option<Turn>> = vec![None; lanes.strips.len()];
        let mut here = start;
        for (k, want) in spec.turns.iter().enumerate() {
            known(&want.at).map_err(|e| step(k) + &e)?;
            let mut passed = 0;
            loop {
                let arrived = reaches(here, &want.at);
                let turn = if arrived { want.turn } else { Turn::Straight };
                let heading = lanes.strips[here].heading.label();
                let next = lanes.follow(here, turn).filter(|_| passed < turns.len());
                let Some(next) = next else {
                    let reason = if arrived {
                        format!("這裡不能{}", turn.label())
                    } else {
                        format!("往{heading}一路直行到不了這個路口")
                    };
                    return Err(format!("{}：{reason}", step(k)));
                };
                for i in lanes.abreast(here) {
                    match turns[i] {
                        Some(before) if before != turn => {
                            let reason = format!("這一截已經走過，那次是{}", before.label());
                            return Err(format!("{}：{reason}", step(k)));
                        }
                        _ => turns[i] = Some(turn),
                    }
                }
                here = next;
                passed += 1;
                if arrived {
                    break;
                }
            }
        }
        // 最後一個轉向之後一路直行，要開回起點那一截
        let heading = lanes.strips[here].heading.label();
        let mut passed = 0;
        while !lanes.abreast(here).any(|i| i == start) {
            let next = lanes.follow(here, Turn::Straight);
            let Some(next) = next.filter(|_| passed < turns.len()) else {
                return Err(format!("：轉完之後往{heading}一路直行回不到起點"));
            };
            for i in lanes.abreast(here) {
                turns[i] = turns[i].or(Some(Turn::Straight));
            }
            here = next;
            passed += 1;
        }
        Ok(NpcRoute {
            name: spec.name.clone(),
            start,
            turns,
        })
    }
}
