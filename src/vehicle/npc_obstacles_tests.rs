use super::super::npc_ahead::Track;
use super::super::npc_chassis;
use super::*;
use crate::world::{ximending_layout, MapLayout, Side};

const CAR: Vec2 = Vec2::new(1.0, 2.0);
const BUS: Vec2 = Vec2::new(1.4, 4.0);

fn body(pos: Vec2, heading: Vec2, half: Vec2, speed: f32) -> Body {
    Body {
        pos,
        heading,
        half,
        velocity: heading * speed,
    }
}

/// 路名、方向的車道段裡最長的那一截：（索引, 右邊那一線的索引）
fn longest(layout: &MapLayout, street: &str, heading: Side) -> (usize, usize) {
    let strips = &layout.lanes.strips;
    (0..strips.len())
        .filter(|&i| {
            let s = &strips[i];
            layout.segments[s.segment].street == street && s.heading == heading
        })
        .filter_map(|i| strips[i].right.map(|r| (i, r)))
        .max_by(|a, b| {
            let length = |i: usize| strips[i].path.length();
            length(a.0).total_cmp(&length(b.0))
        })
        .expect("有兩線的車道段")
}

#[test]
fn rectangles_overlap_only_when_they_touch() {
    let me = body(Vec2::ZERO, Vec2::NEG_Y, CAR, 0.0);
    // 並排：中心差 2 m 剛好貼著；前後差 4 m 剛好貼著
    for (offset, expected) in [
        (Vec2::new(1.99, 0.0), true),
        (Vec2::new(2.01, 0.0), false),
        (Vec2::new(0.0, 3.99), true),
        (Vec2::new(0.0, 4.01), false),
    ] {
        assert_eq!(
            me.overlaps(&body(offset, Vec2::Y, CAR, 0.0)),
            expected,
            "{offset}"
        );
    }
    // 橫著停的：前後只要 2 + 1 = 3 m
    assert!(me.overlaps(&body(Vec2::new(0.0, 2.99), Vec2::X, CAR, 0.0)));
    assert!(!me.overlaps(&body(Vec2::new(0.0, 3.01), Vec2::X, CAR, 0.0)));
    // 斜 45° 的角落：外接方框重疊、車身沒碰到
    let slanted = body(
        Vec2::new(2.7, 3.3),
        Vec2::new(1.0, 1.0).normalize(),
        CAR,
        0.0,
    );
    assert!(!me.overlaps(&slanted));
    let closer = Body {
        pos: Vec2::new(1.8, 2.2),
        ..slanted
    };
    assert!(me.overlaps(&closer) && closer.overlaps(&me));
}

#[test]
fn what_a_moving_body_sweeps_runs_from_where_it_is_to_where_it_gets() {
    // 車頭朝北、往東滑：掃過的地方寬是車長、長是車寬加走過的 10 m
    let sliding = Body {
        velocity: Vec2::X * 5.0,
        ..body(Vec2::new(3.0, 7.0), Vec2::NEG_Y, CAR, 0.0)
    };
    let swept = sliding.swept(2.0);
    assert!(swept.pos.distance(Vec2::new(8.0, 7.0)) < 1e-4, "{swept:?}");
    assert!((swept.extent(Vec2::X) - 6.0).abs() < 1e-4, "{swept:?}");
    assert!((swept.extent(Vec2::Y) - 2.0).abs() < 1e-4, "{swept:?}");
    // 停著的只佔自己那一塊
    let still = body(Vec2::ZERO, Vec2::NEG_Y, BUS, 0.0);
    assert_eq!(still.swept(9.0), still);
}

#[test]
fn a_car_sees_what_is_in_its_lane_and_not_beside_it() {
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let (lane, beside) = longest(&layout, "中華路", Side::South);
    let track = Track::Strip(lane);
    let ahead = Ahead::new(lanes, &track, 20.0, |_| None, 60.0);
    let on = |strip: usize, along: f32| lanes.strips[strip].path.at(along);
    let car = |strip: usize, along: f32, speed: f32| {
        let p = on(strip, along);
        body(p.pos, p.heading, CAR, speed)
    };
    // 中心在前面 30 m 的車：再走 30 − 2 − 2 = 26 m 會碰到，它以 5 m/s 往前
    let hit = contact(&ahead, CAR, 50.0, &car(lane, 50.0, 5.0)).expect("擋在前面");
    assert!((hit.distance - 26.0).abs() < 0.05, "{hit:?}");
    assert!((hit.speed - 5.0).abs() < 1e-3);
    // 對著我開來的：車速當成 0
    let oncoming = Body {
        velocity: Vec2::NEG_Y * 5.0,
        ..car(lane, 50.0, 0.0)
    };
    assert_eq!(
        contact(&ahead, CAR, 50.0, &oncoming).map(|c| c.speed),
        Some(0.0)
    );
    // 隔壁車道的、後面的、看不到那麼遠的都不算
    assert_eq!(contact(&ahead, CAR, 50.0, &car(beside, 50.0, 0.0)), None);
    assert_eq!(contact(&ahead, CAR, 50.0, &car(lane, 14.0, 0.0)), None);
    assert_eq!(contact(&ahead, CAR, 20.0, &car(lane, 50.0, 0.0)), None);
    // 旁邊擠進我這一線、已經貼著我的車：中心在我後面的不算，不然兩台都開不走
    let p = on(lane, 20.0);
    let right = Vec2::new(-p.heading.y, p.heading.x);
    let squeezing = |ahead: f32| body(p.pos + right * 1.8 + p.heading * ahead, p.heading, CAR, 0.0);
    assert!(contact(&ahead, CAR, 50.0, &squeezing(1.0)).is_some());
    assert_eq!(contact(&ahead, CAR, 50.0, &squeezing(-1.0)), None);
    // 已經貼在前面：距離 0
    let touching = contact(&ahead, CAR, 50.0, &car(lane, 23.5, 0.0)).expect("貼在前面");
    assert!(touching.distance.abs() < 1e-6);
    // 站在車道邊、伸進車身側面留的 15 cm 之內的人算擋路，再外面一點就不算
    let p = on(lane, 40.0);
    let right = Vec2::new(-p.heading.y, p.heading.x);
    let person = |off: f32| body(p.pos + right * off, p.heading, Vec2::splat(0.3), 0.0);
    assert!(contact(&ahead, CAR, 50.0, &person(1.40)).is_some());
    assert!(contact(&ahead, CAR, 50.0, &person(1.50)).is_none());
}

#[test]
fn a_turning_car_looks_along_the_turn() {
    // 峨嵋街往東右轉進西寧南路：停在轉完那一線上的車看得到，停在彎外側對面的看不到
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let route = layout.route("峨嵋環");
    let track = Track::Strip(route.start);
    let from = lanes.strips[route.start].path.length() - 3.0;
    let ahead = Ahead::new(lanes, &track, from, |i| route.turn_at(i), 40.0);
    let link = lanes
        .next_link(route.start, route.turn_at(route.start))
        .expect("能右轉");
    let into = &lanes.strips[lanes.links[link].to].path;
    let there = into.at(3.0);
    let hit = contact(&ahead, CAR, 40.0, &body(there.pos, there.heading, CAR, 0.0));
    let expected = 3.0 + lanes.links[link].path.length() + 3.0 - 4.0;
    assert!(
        (hit.expect("轉完就會碰到").distance - expected).abs() < 0.3,
        "{hit:?} {expected}"
    );
    // 直直開會撞上、照彎道開碰不到：轉完那一線再過去，兩台車寬的一半加 0.5 m
    let start = ahead.at(0.0);
    let across = (into.at(0.0).pos - start.pos).dot(start.heading);
    let straight_on = start.pos + start.heading * (across + 1.0 + 1.0 + 0.5);
    let beyond = body(straight_on, Vec2::Y, CAR, 0.0);
    assert_eq!(contact(&ahead, CAR, 40.0, &beyond), None);
}

#[test]
fn a_turning_car_minds_what_stands_beside_it_but_not_what_moves() {
    // 要右轉的車右邊停著一台公車：中心在我後面 1 m，車頭在我前面 3 m，右轉會掃到它的車頭
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let route = layout.route("峨嵋環");
    let link = lanes
        .next_link(route.start, route.turn_at(route.start))
        .expect("能右轉");
    // 弧的起點在前面 0.5 m
    let (arc, ..) = lanes.links[link].path.curves().next().expect("有彎道");
    let track = Track::Link(link);
    let ahead = Ahead::new(lanes, &track, arc - 0.5, |i| route.turn_at(i), 40.0);
    let start = ahead.at(0.0);
    let right = Vec2::new(-start.heading.y, start.heading.x);
    let bus = |off: f32, speed: f32| {
        let pos = start.pos - start.heading + right * off;
        contact(&ahead, CAR, 40.0, &body(pos, start.heading, BUS, speed))
    };
    let hit = bus(2.7, 0.0).expect("右轉會碰到");
    assert!(hit.distance > 0.0 && hit.distance < 8.0, "{hit:?}");
    // 還在開的由它自己讓；已經貼著我的（隔不到 15 cm）不算，不然永遠開不走
    assert_eq!(bus(2.7, 2.0), None);
    assert_eq!(bus(2.5, 0.0), None);
}

/// 在 lane 的 along 換到 to：這時的車速、旁邊的東西
fn change(
    layout: &MapLayout,
    lane: usize,
    to: usize,
    along: f32,
    half: Vec2,
    speed: f32,
    others: &[Body],
) -> Option<LanePath> {
    let mover = Mover {
        from: layout.lanes.strips[lane].path.at(along),
        half,
        speed,
        // 晴天、轉向很靈活的車：4 m/s² 的橫向加速度
        tightest: speed * speed / 4.0,
        clear_to: 0.0,
        reserve: 0.0,
    };
    plan_change(&layout.lanes, to, &mover, others)
}

#[test]
fn a_change_ends_on_the_new_lane_before_the_stop_line() {
    let layout = ximending_layout();
    let (lane, to) = longest(&layout, "中華路", Side::South);
    let target = &layout.lanes.strips[to];
    let radius = |path: &LanePath| path.curves().map(|c| c.2).fold(f32::INFINITY, f32::min);
    // 14 m/s：半徑 49 m，橫移 3.25 m 要 25.0 m
    let path = change(&layout, lane, to, 20.0, CAR, 14.0, &[]).expect("空的車道");
    assert!((radius(&path) - 49.0).abs() < 0.1, "{}", radius(&path));
    let end = path.at(path.length());
    let (at, off) = target.path.project(end.pos);
    assert!((at - 45.0).abs() < 0.1 && off.abs() < 0.01, "{at} {off}");
    assert!(end.heading.dot(target.heading.outward()) > 0.9999);
    // 停著的車有空間時用 20 m 的半徑；離停車點只剩 8 m 時縮小半徑，剩 2 m 就不換了
    let stop = target.stops[0].at;
    let left = |room: f32| change(&layout, lane, to, stop - room - 3.0, CAR, 0.0, &[]);
    assert!((radius(&left(30.0).expect("夠遠")) - 20.0).abs() < 0.1);
    let short = left(8.0).expect("縮小半徑換得過去");
    assert!(
        radius(&short) < 10.0
            && short
                .at(short.length())
                .pos
                .distance(target.path.at(stop).pos)
                > 3.0
    );
    assert_eq!(left(2.0), None);
    // 開得快、又剩不多：不用先減速就轉得過去的半徑換不完，不換
    let from = stop - 23.0;
    assert_eq!(change(&layout, lane, to, from, CAR, 14.0, &[]), None);
}

#[test]
fn a_change_leaves_room_for_the_next_one_and_for_the_end_of_the_lane() {
    let layout = ximending_layout();
    let (lane, to) = longest(&layout, "中華路", Side::South);
    let target = &layout.lanes.strips[to];
    // 離停止線 30 m（車頭起算），之後還要再換一線、要留 20 m：剩下的 9 m 內就換完；要留 28 m 就不換
    let begin = target.stops[0].at - 30.0 - CAR.y;
    let plan = |reserve: f32| {
        let mover = Mover {
            from: layout.lanes.strips[lane].path.at(begin),
            half: CAR,
            speed: 0.0,
            tightest: 0.0,
            clear_to: 0.0,
            reserve,
        };
        let path = plan_change(&layout.lanes, to, &mover, &[])?;
        Some(target.path.project(path.at(path.length()).pos).0 - begin)
    };
    assert!(plan(0.0).expect("夠遠") > 9.0);
    assert!(plan(20.0).expect("半徑小一點") < 9.0);
    assert_eq!(plan(28.0), None);
    // 一次橫移兩線（6.5 m）、只剩 5 m：半徑 2 m 要轉過頭才到得了，不換
    let across_two = layout.lanes.strips[to].right.expect("三線");
    let begin = target.stops[0].at - 1.0 - 5.0 - CAR.y;
    assert_eq!(
        change(&layout, lane, across_two, begin, CAR, 0.0, &[]),
        None
    );
    // 沒有停止線的車道，最多用到它的盡頭
    let mut bare = target.clone();
    bare.stops.clear();
    let length = bare.path.length();
    assert_eq!(room_ahead(&bare, length - 12.0, CAR.y), 12.0);
}

#[test]
fn a_change_waits_for_a_gap() {
    let layout = ximending_layout();
    let (lane, to) = longest(&layout, "中華路", Side::South);
    let car = |along: f32, speed: f32| {
        let p = layout.lanes.strips[to].path.at(along);
        body(p.pos, p.heading, CAR, speed)
    };
    let can =
        |speed: f32, other: Body| change(&layout, lane, to, 40.0, CAR, speed, &[other]).is_some();
    // 並排的不行，車速一樣時一直並排
    assert!(!can(0.0, car(40.0, 0.0)));
    assert!(!can(10.0, car(41.0, 10.0)));
    // 後面：車尾 38、它的車頭差 2.9 m 不行、3.1 m 可以；比我快 4 m/s 時要多留 8 m
    assert!(!can(0.0, car(33.1, 0.0)) && can(0.0, car(32.9, 0.0)));
    assert!(!can(6.0, car(25.1, 10.0)) && can(6.0, car(24.9, 10.0)));
    // 沒開在正中間、偏了 1 m 的也算在那一線上
    let mut off = car(33.1, 0.0);
    off.pos += off.heading.perp();
    assert!(!can(0.0, off));
    // 前面：停著的要離得夠我換完再煞停；一樣快的不用
    assert!(!can(10.0, car(70.0, 0.0)));
    assert!(can(10.0, car(56.0, 10.0)));
    // 自己這一線的前車也一樣：停著的擋住，一樣快的跟在後面換
    let own = |along: f32, speed: f32| {
        let p = layout.lanes.strips[lane].path.at(along);
        body(p.pos, p.heading, CAR, speed)
    };
    assert!(!can(10.0, own(51.0, 0.0)) && can(10.0, own(51.0, 10.0)));
}

#[test]
fn a_stopped_car_only_pulls_out_when_it_clears_the_obstacle() {
    // 停在障礙後面 gap 公尺，換到旁邊那一線：整段路上車身和障礙都隔 15 cm 以上，隔太近就不出去
    let layout = ximending_layout();
    let (lane, to) = longest(&layout, "中華路", Side::South);
    let path = &layout.lanes.strips[lane].path;
    let pull_out = |half: Vec2, gap: f32| {
        let blocked = path.at(40.0 + half.y + gap + CAR.y);
        let parked = body(blocked.pos, blocked.heading, CAR, 0.0);
        let plan = change(&layout, lane, to, 40.0, half, 0.0, &[parked]);
        if let Some(plan) = &plan {
            for k in 0..=200 {
                let on = plan.at(plan.length() * k as f32 / 200.0);
                assert!(
                    !Body::at(on, half + Vec2::splat(0.1)).overlaps(&parked),
                    "{gap} {on:?}"
                );
            }
        }
        plan.is_some()
    };
    assert!(pull_out(CAR, 3.0) && pull_out(BUS, 7.5));
    assert!(pull_out(CAR, 2.0) && !pull_out(BUS, 5.0));
    assert!(!pull_out(CAR, 0.3) && !pull_out(BUS, 0.3));
}

#[test]
fn every_lane_leaves_room_to_go_round_what_stands_in_it() {
    // 照停車的距離停在障礙後面，每一條夠長的車道都轉得到隔壁那一線：車、人、3 m 寬的拒馬。
    // 公車繞不過 3 m 寬車道上的拒馬，只看車和人
    use VehicleType::{Bus, Car, Scooter, Taxi};
    let layout = ximending_layout();
    let person = Vec2::splat(0.25);
    let barrier = Vec2::new(1.5, 0.15);
    let mut tried = 0;
    for (lane, strip) in layout.lanes.strips.iter().enumerate() {
        if strip.path.length() < 60.0 {
            continue;
        }
        for to in [strip.left, strip.right].into_iter().flatten() {
            for (kind, what) in [(Car, 3), (Taxi, 3), (Scooter, 3), (Bus, 2)] {
                let size = npc_chassis(kind).0;
                let half = Vec2::new(size.x, size.z) / 2.0;
                for obstacle in [CAR, person, barrier].into_iter().take(what) {
                    let at = strip
                        .path
                        .at(20.0 + half.y + obstacle_gap(kind) + obstacle.y);
                    let obstacle = body(at.pos, at.heading, obstacle, 0.0);
                    let plan = change(&layout, lane, to, 20.0, half, 0.0, &[obstacle]);
                    assert!(plan.is_some(), "{kind:?} {lane} → {to} {obstacle:?}");
                    tried += 1;
                }
            }
        }
    }
    assert!(tried > 500, "{tried}");
}

#[test]
fn going_round_needs_the_next_lane_free_past_the_obstacle() {
    // 停在障礙後面 3 m；隔壁那一線也停著車。換得過去、但之後過不了障礙，就不換
    let layout = ximending_layout();
    let (lane, to) = longest(&layout, "中華路", Side::South);
    let on = |strip: usize, along: f32| {
        let p = layout.lanes.strips[strip].path.at(along);
        body(p.pos, p.heading, CAR, 0.0)
    };
    // 障礙佔沿路 45～49 m，車身要到 51 m 才整個過去
    let plan = |beside: f32, clear_to: f32| {
        let mover = Mover {
            from: layout.lanes.strips[lane].path.at(40.0),
            half: CAR,
            speed: 0.0,
            tightest: 0.0,
            clear_to,
            reserve: 0.0,
        };
        plan_change(&layout.lanes, to, &mover, &[on(lane, 47.0), on(to, beside)]).is_some()
    };
    assert!(plan(50.5, 0.0) && !plan(50.5, 11.0));
    assert!(!plan(54.5, 11.0) && plan(56.0, 11.0));
}

#[test]
fn going_round_only_waits_for_moving_cars_outside_the_lane_it_takes() {
    // 三線的中間那一線，公車停在障礙後面 7.5 m。要換過去的那一線上，剛開過車頭的車跟在它後面就好，
    // 停著的才擋住；另一邊那一線的公車隨時可能停在旁邊，車尾會甩過去：等它開過去
    let layout = ximending_layout();
    let (first, middle) = longest(&layout, "中華路", Side::South);
    let strips = &layout.lanes.strips;
    let last = strips[middle].right.expect("三線");
    let there = |strip: usize, ahead: f32, half: Vec2, speed: f32| {
        let on = strips[strip].path.at(40.0 + ahead);
        body(on.pos, on.heading, half, speed)
    };
    let obstacle = BUS.y + 7.5 + CAR.y;
    let goes = |to: usize, other: Body| {
        let mover = Mover {
            from: strips[middle].path.at(40.0),
            half: BUS,
            speed: 0.0,
            tightest: 0.0,
            clear_to: obstacle + CAR.y + BUS.y,
            reserve: 0.0,
        };
        let others = [there(middle, obstacle, CAR, 0.0), other];
        plan_change(&layout.lanes, to, &mover, &others).is_some()
    };
    for (to, away) in [(first, last), (last, first)] {
        assert!(goes(to, there(to, 7.0, CAR, 11.0)), "{to}：前面的走了");
        assert!(!goes(to, there(to, 7.0, CAR, 0.0)), "{to}：前面的停著");
        assert!(
            !goes(to, there(away, -4.0, BUS, 8.0)),
            "{to}：另一邊正開過去"
        );
        assert!(
            goes(to, there(away, 15.0, BUS, 8.0)),
            "{to}：另一邊的過去了"
        );
    }
}

#[test]
fn a_bus_swinging_out_stays_on_the_road_on_both_sides() {
    // 三線的路，從最外側的兩線往中間換：轉得急，車尾會甩出這塊車行道的邊；轉得緩就不會
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let middle = (0..lanes.strips.len())
        .find(|&i| {
            let strip = &lanes.strips[i];
            strip.left.is_some_and(|l| lanes.strips[l].left.is_none())
                && strip.right.is_some_and(|r| lanes.strips[r].right.is_none())
        })
        .expect("有三線的路");
    let path = &lanes.strips[middle].path;
    for from in [lanes.strips[middle].left, lanes.strips[middle].right] {
        let begin = lanes.strips[from.unwrap()].path.at(10.0);
        let (along, lateral) = path.project(begin.pos);
        let stays = |radius: f32| {
            let end = path.at(along + change_length(lateral.abs(), radius)).pos;
            let change = LanePath::shift(begin.pos, begin.heading, end);
            stays_on_road(lanes, middle, &change, BUS)
        };
        assert!(!stays(8.0) && stays(40.0), "{from:?}");
    }
}
