//! NPC 車互相擋住時誰先走：照「誰在等誰」找繞成一圈的車

use std::collections::HashMap;

use bevy::prelude::*;

/// 車速比這個慢就當作停著（m/s）
pub(super) const STANDSTILL: f32 = 0.3;

/// me 和別台 NPC 車互相擋住（甲等乙、乙等甲，或更多台繞成一圈），而且是那一圈裡 `Entity` 排序最前面的：
/// 誰先都行，每一幀都選到同一台就好。
/// waiting 是每一台停著、被擋住的 NPC 車，和擋住它的東西
pub(super) fn goes_first(me: Entity, waiting: &HashMap<Entity, Entity>) -> bool {
    let (mut at, mut earliest) = (me, me);
    // 一圈最多就是全部的車；走完還沒回到 me，是通到別人的圈，或等的不是停著的 NPC 車
    for _ in 0..waiting.len() {
        let Some(&ahead) = waiting.get(&at) else {
            return false;
        };
        if ahead == me {
            return earliest == me;
        }
        earliest = earliest.min(ahead);
        at = ahead;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 照排序編成 0～5 的車，pairs 是（等的, 被等的）
    fn first(pairs: &[(usize, usize)]) -> Vec<usize> {
        let mut world = World::new();
        let mut cars: Vec<Entity> = (0..6).map(|_| world.spawn_empty().id()).collect();
        cars.sort();
        let waiting = pairs.iter().map(|&(a, b)| (cars[a], cars[b])).collect();
        (0..6).filter(|&i| goes_first(cars[i], &waiting)).collect()
    }

    #[test]
    fn the_earliest_car_of_a_ring_goes_first() {
        assert_eq!(first(&[(0, 1), (1, 0)]), [0]);
        assert_eq!(first(&[(5, 2), (2, 4), (4, 5)]), [2]);
        // 兩圈各放一台
        assert_eq!(first(&[(0, 1), (1, 0), (3, 4), (4, 3)]), [0, 3]);
    }

    #[test]
    fn a_queue_has_nobody_going_first() {
        // 1 等 2、2 等 3，3 沒在等
        assert_eq!(first(&[(1, 2), (2, 3)]), Vec::<usize>::new());
        assert_eq!(first(&[]), Vec::<usize>::new());
        // 排在一圈後面的車，排序再前面也不算在圈裡
        assert_eq!(first(&[(0, 2), (2, 3), (3, 2)]), [2]);
    }
}
