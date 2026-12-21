//! 徒步廣場的測試：資料檔的讀檔檢查、西門町的真實資料

use super::blocks::*;
use super::tests::assert_osm_error;
use super::*;

fn rect_spec(min_x: f32, max_x: f32, min_z: f32, max_z: f32) -> RectSpec {
    RectSpec {
        min_x,
        max_x,
        min_z,
        max_z,
    }
}

fn plaza_spec(id: &str, rects: &[RectSpec]) -> PlazaSpec {
    PlazaSpec {
        id: id.to_string(),
        name: None,
        rects: rects.to_vec(),
    }
}

// ============================================================================
// 讀檔檢查
// ============================================================================

#[test]
fn test_map_loads_with_a_valid_plaza() {
    let mut osm = super::tests::test_osm();
    osm.plazas
        .push(plaza_spec("w9", &[rect_spec(60.0, 70.0, -20.0, -10.0)]));
    let errors = super::tests::errors_of(&osm, &super::tests::test_own());
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn plaza_with_an_empty_or_inverted_rect_is_reported() {
    assert_osm_error(
        |osm| {
            osm.plazas.push(plaza_spec(
                "w9",
                &[
                    rect_spec(60.0, 70.0, -20.0, -10.0),
                    rect_spec(70.0, 70.0, -20.0, -10.0),
                ],
            ));
        },
        "廣場 #0（w9）矩形 #1：min 必須小於 max",
    );
    assert_osm_error(
        |osm| {
            osm.plazas
                .push(plaza_spec("w9", &[rect_spec(60.0, 70.0, -10.0, -20.0)]));
        },
        "廣場 #0（w9）矩形 #0：min 必須小於 max",
    );
    assert_osm_error(
        |osm| {
            osm.plazas
                .push(plaza_spec("w9", &[rect_spec(60.0, f32::NAN, -20.0, -10.0)]));
        },
        "廣場 #0（w9）矩形 #0：min 必須小於 max",
    );
}

#[test]
fn plaza_rect_outside_the_bounds_is_reported() {
    for outside in [
        rect_spec(-100.5, 70.0, -20.0, -10.0),
        rect_spec(60.0, 100.5, -20.0, -10.0),
        rect_spec(60.0, 70.0, -100.5, -10.0),
        rect_spec(60.0, 70.0, -20.0, 100.5),
    ] {
        assert_osm_error(
            |osm| {
                osm.plazas.push(plaza_spec(
                    "w9",
                    &[rect_spec(60.0, 70.0, -20.0, -10.0), outside],
                ));
            },
            "廣場 #0（w9）矩形 #1：超出邊界",
        );
    }
}

#[test]
fn plazas_with_the_same_id_are_reported() {
    assert_osm_error(
        |osm| {
            osm.plazas
                .push(plaza_spec("w9", &[rect_spec(60.0, 70.0, -20.0, -10.0)]));
            osm.plazas
                .push(plaza_spec("w8", &[rect_spec(60.0, 70.0, 10.0, 20.0)]));
            osm.plazas
                .push(plaza_spec("w9", &[rect_spec(80.0, 90.0, 10.0, 20.0)]));
        },
        "廣場 #2（w9）：和 #0 同 id",
    );
}

// ============================================================================
// 西門町的真實資料
// ============================================================================

fn ximending_osm() -> OsmFile {
    bevy::asset::ron::from_str(super::XIMENDING_OSM_RON).expect("西門町的資料檔要能解析")
}

/// 資料檔裡某條路（第一段）的中線位置與路寬
fn street_at_width(osm: &OsmFile, name: &str) -> (f32, f32) {
    let seg = osm
        .roads
        .iter()
        .find(|s| s.street == name)
        .unwrap_or_else(|| panic!("資料檔沒有「{name}」"));
    (seg.at, seg.width)
}

#[test]
fn ximending_has_the_seven_osm_plazas_and_the_hanzhong_diagonal() {
    let osm = ximending_osm();
    let ids: Vec<&str> = osm.plazas.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "w222078687",
            "w222080304",
            "w232326526",
            "w281128895",
            "w453295747",
            "w522076066",
            "w527996173",
            "漢中街斜段",
        ]
    );
    for plaza in &osm.plazas {
        let expected = (plaza.id == "w522076066").then_some("約會廣場");
        assert_eq!(plaza.name.as_deref(), expected, "{} 的名稱", plaza.id);
        if plaza.id.starts_with('w') {
            assert_eq!(plaza.rects.len(), 1, "{} 取外接矩形，只有一個", plaza.id);
        }
    }
}

#[test]
fn hanzhong_diagonal_steps_from_emei_to_chengdu_six_metres_a_row() {
    let osm = ximending_osm();
    let rows = &osm
        .plazas
        .iter()
        .find(|p| p.id == "漢中街斜段")
        .expect("要有漢中街斜段")
        .rects;
    let (emei_at, emei_width) = street_at_width(&osm, "峨嵋街");
    let (chengdu_at, chengdu_width) = street_at_width(&osm, "成都路");
    let (_, hanzhong_width) = street_at_width(&osm, "漢中街");
    // 立面線在 0.05 m 的格點上（中線取到 0.1 m ± 半個路寬），和讀進來的值只差浮點誤差
    let emei_south = emei_at + emei_width / 2.0;
    let chengdu_north = chengdu_at - chengdu_width / 2.0;
    assert!(
        (rows[0].min_z - emei_south).abs() < JUNCTION_EPSILON,
        "從峨嵋街南側立面線 {emei_south} 起：{:?}",
        rows[0]
    );
    assert!(
        (rows.last().unwrap().max_z - chengdu_north).abs() < JUNCTION_EPSILON,
        "到成都路北側立面線 {chengdu_north} 止：{:?}",
        rows.last()
    );
    for (k, pair) in rows.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        assert_eq!(a.max_z, b.min_z, "第 {k}、{} 列要相接", k + 1);
        assert!(
            (a.max_z - a.min_z - 6.0).abs() < JUNCTION_EPSILON,
            "第 {k} 列高 6 m：{a:?}"
        );
        // 每一列各邊取到 0.1 m，最多各少 0.05 m
        let overlap = a.max_x.min(b.max_x) - a.min_x.max(b.min_x);
        assert!(
            overlap >= hanzhong_width - 0.1 - JUNCTION_EPSILON,
            "第 {k}、{} 列重疊 {overlap} m，路面要接得起來（漢中街寬 {hanzhong_width}）",
            k + 1
        );
    }
    let last = rows.last().unwrap();
    let height = last.max_z - last.min_z;
    assert!(
        (3.0..9.0).contains(&height),
        "最後一列不到 3 m 時併進前一列：{last:?}"
    );
}

// ============================================================================
// 廣場矩形：相減、裁切、補縫、互不重疊
// ============================================================================

fn r(min_x: f32, min_z: f32, max_x: f32, max_z: f32) -> Rect {
    Rect::new(min_x, min_z, max_x, max_z)
}

fn osm_piece(owner: &str, rank: usize, rect: Rect) -> PlazaPiece {
    PlazaPiece {
        owner: owner.to_string(),
        rank,
        osm: true,
        fill: 0,
        rect,
    }
}

/// 補縫補出來的矩形，照位置排（比較時和產生的順序無關）
fn filled(pieces: &[PlazaPiece]) -> Vec<Rect> {
    let mut rects: Vec<Rect> = pieces
        .iter()
        .filter(|p| p.fill > 0)
        .map(|p| p.rect)
        .collect();
    rects.sort_by(|a, b| {
        (a.min.x, a.min.y)
            .partial_cmp(&(b.min.x, b.min.y))
            .expect("座標都是有限數")
    });
    rects
}

#[test]
fn subtracting_a_rect_in_the_middle_leaves_four_pieces_around_it() {
    assert_eq!(
        subtract(r(0.0, 0.0, 10.0, 10.0), r(3.0, 4.0, 6.0, 7.0)),
        [
            r(0.0, 0.0, 10.0, 4.0),
            r(0.0, 7.0, 10.0, 10.0),
            r(0.0, 4.0, 3.0, 7.0),
            r(6.0, 4.0, 10.0, 7.0),
        ]
    );
}

#[test]
fn subtracting_a_rect_that_only_touches_or_covers_it() {
    let a = r(0.0, 0.0, 10.0, 10.0);
    assert_eq!(subtract(a, r(10.0, 0.0, 20.0, 10.0)), [a], "只碰到邊不扣");
    assert_eq!(subtract(a, r(-1.0, -1.0, 11.0, 11.0)), [], "整個蓋住就沒了");
    assert_eq!(
        subtract(a, r(8.0, -1.0, 11.0, 11.0)),
        [r(0.0, 0.0, 8.0, 10.0)],
        "蓋住一整邊只剩一塊"
    );
}

#[test]
fn osm_plaza_gives_way_to_roads_and_drops_slivers_under_a_metre() {
    assert_eq!(
        clip_plaza(r(0.0, 0.0, 12.0, 10.0), &[r(10.0, -50.0, 20.0, 50.0)]),
        [r(0.0, 0.0, 10.0, 10.0)]
    );
    // 地標蓋住大半，剩下東邊一條
    assert_eq!(
        clip_plaza(r(0.0, 0.0, 10.0, 10.0), &[r(-1.0, -1.0, 9.01, 11.0)]),
        [],
        "0.99 m 寬的丟掉"
    );
    assert_eq!(
        clip_plaza(r(0.0, 0.0, 10.0, 10.0), &[r(-1.0, -1.0, 8.99, 11.0)]),
        [r(8.99, 0.0, 10.0, 10.0)],
        "1.01 m 寬的留著"
    );
    assert_eq!(
        clip_plaza(r(0.0, 0.0, 10.0, 10.0), &[r(-1.0, -1.0, 9.0, 11.0)]),
        [r(9.0, 0.0, 10.0, 10.0)],
        "剛好 1 m 寬的留著"
    );
}

#[test]
fn gap_narrower_than_a_lot_between_a_plaza_and_a_road_is_paved() {
    for (gap, paved) in [(5.998, true), (5.9995, false)] {
        let mut pieces = vec![osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0))];
        let road = r(10.0 + gap, -50.0, 30.0, 50.0);
        fill_gaps(&mut pieces, &[road], 1);
        let expected = if paved {
            vec![r(10.0, 0.0, 10.0 + gap, 10.0)]
        } else {
            vec![]
        };
        assert_eq!(filled(&pieces), expected, "縫 {gap} m");
    }
}

#[test]
fn gap_within_a_centimetre_counts_as_flush() {
    for (gap, paved) in [(0.005, false), (0.02, true)] {
        let mut pieces = vec![osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0))];
        fill_gaps(&mut pieces, &[r(10.0 + gap, -50.0, 30.0, 50.0)], 1);
        assert_eq!(filled(&pieces).len(), usize::from(paved), "縫 {gap} m");
    }
}

#[test]
fn fill_strips_thinner_than_a_centimetre_along_the_edge_are_dropped() {
    // A 東邊 2 m 外的路伸到 z 5、4 m 外的路從 z 5 開始，3 m 外的路在 z 4～5.005：
    // z 5～5.005 這一段最近的是 3 m 外那條，補出來只有 5 mm 寬，當作貼齊、不補
    let mut pieces = vec![osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0))];
    let partners = [
        r(12.0, -50.0, 30.0, 5.0),
        r(13.0, 4.0, 30.0, 5.005),
        r(14.0, 5.0, 30.0, 50.0),
    ];
    fill_gaps(&mut pieces, &partners, 1);
    assert_eq!(
        filled(&pieces),
        [r(10.0, 0.0, 12.0, 5.0), r(10.0, 5.005, 14.0, 10.0)]
    );
}

#[test]
fn float_residue_next_to_a_plaza_does_not_keep_the_fill_going() {
    // 街屋的邊界是面寬用 f32 累加出來的：和廣場 0.1 m 的座標差一個 ulp
    let plaza_west = -4.1_f32;
    let house_east = f32::from_bits(plaza_west.to_bits() + 1);
    assert!(house_east < plaza_west);
    let mut pieces = vec![osm_piece("w1", 0, r(plaza_west, 6.5, 16.2, 12.5))];
    let partners = [
        r(-30.0, 6.5, house_east, 12.5),
        // 北邊 3 m 外的路：這條縫要補
        r(-50.0, -10.0, 50.0, 3.5),
    ];
    let rounds = fill_gaps(&mut pieces, &partners, 1);
    assert_eq!(filled(&pieces), [r(plaza_west, 3.5, 16.2, 6.5)]);
    assert_eq!(rounds, 1, "補完北邊那條就停");
}

#[test]
fn fill_that_opens_a_new_gap_is_paved_in_the_next_round() {
    // A 的東邊 3.9 m 外是路、南邊 5.9 m 外是 B（B 比 A 寬，伸到路邊）：
    // 第一輪補 A 東、A 南兩條，兩條補縫之間 3.9 × 5.9 的角第二輪才看得到
    let mut pieces = vec![
        osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0)),
        osm_piece("w2", 1, r(0.0, 15.9, 13.9, 25.0)),
    ];
    let road = r(13.9, -50.0, 30.0, 50.0);
    let rounds = fill_gaps(&mut pieces, &[road], 1);
    assert_eq!(rounds, 2);
    let fills = filled(&pieces);
    assert!(fills.contains(&r(10.0, 10.0, 13.9, 15.9)), "{fills:?}");
    let area: f32 = fills.iter().map(|f| f.width() * f.height()).sum();
    assert!(
        (area - 13.9 * 15.9 + 10.0 * 10.0).abs() < 0.01,
        "A、B、路之間剛好補滿：{fills:?}"
    );
}

#[test]
fn fill_stops_at_the_nearest_thing_in_front_of_the_edge() {
    // 廣場東邊 2 m 外有一棟房子（只擋中間一段），5 m 外是路：
    // 擋住的那段補到房子為止，不越過房子補到路邊
    let mut pieces = vec![osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0))];
    let partners = [r(12.0, 2.0, 14.0, 8.0), r(15.0, -50.0, 30.0, 50.0)];
    fill_gaps(&mut pieces, &partners, 1);
    assert_eq!(
        filled(&pieces),
        [
            r(10.0, 0.0, 15.0, 2.0),
            r(10.0, 2.0, 12.0, 8.0),
            r(10.0, 8.0, 15.0, 10.0),
        ]
    );
}

#[test]
fn gap_goes_to_the_nearest_plaza_across_it_not_one_farther_behind() {
    // A（排第 2）東邊 2 m 外是 B（排第 1），B 後面疊著排第 0 的 C（4 m 外）：中間的縫算 B，C 被 B 擋住
    let mut pieces = vec![
        osm_piece("w3", 2, r(0.0, 0.0, 10.0, 10.0)),
        osm_piece("w2", 1, r(12.0, 0.0, 20.0, 10.0)),
        osm_piece("w1", 0, r(14.0, -5.0, 30.0, 15.0)),
    ];
    fill_gaps(&mut pieces, &[], 1);
    let fills: Vec<(&str, Rect)> = pieces
        .iter()
        .filter(|p| p.fill > 0)
        .map(|p| (p.owner.as_str(), p.rect))
        .collect();
    assert_eq!(fills, [("w2", r(10.0, 0.0, 12.0, 10.0))]);
}

#[test]
fn gap_bounded_by_overlapping_plazas_goes_to_the_one_listed_first_whatever_the_order() {
    // OpenStreetMap 的矩形在互不重疊之前可以疊在一起：B（排第 1）和 C（排第 0）的西緣都在 A（排第 2）東邊 2 m 外，
    // 縫算排最前面的 C，不看哪一塊先處理
    let a = osm_piece("w3", 2, r(0.0, 0.0, 10.0, 10.0));
    let b = osm_piece("w2", 1, r(12.0, 0.0, 20.0, 10.0));
    let c = osm_piece("w1", 0, r(12.0, 0.0, 25.0, 10.0));
    for mut pieces in [
        vec![a.clone(), b.clone(), c.clone()],
        vec![b.clone(), a.clone(), c.clone()],
        vec![c.clone(), b.clone(), a.clone()],
    ] {
        fill_gaps(&mut pieces, &[], 1);
        let fills: Vec<(&str, Rect)> = pieces
            .iter()
            .filter(|p| p.fill > 0)
            .map(|p| (p.owner.as_str(), p.rect))
            .collect();
        assert_eq!(fills, [("w1", r(10.0, 0.0, 12.0, 10.0))]);
    }
}

#[test]
fn gap_between_two_plazas_goes_to_the_one_listed_first() {
    let osm = osm_piece("w1", 0, r(10.0, 0.0, 20.0, 10.0));
    let forecourt = PlazaPiece {
        owner: "廟前庭".to_string(),
        rank: 1,
        osm: false,
        fill: 0,
        rect: r(0.0, 0.0, 7.0, 10.0),
    };
    // 哪一塊先處理都一樣
    for mut pieces in [
        vec![osm.clone(), forecourt.clone()],
        vec![forecourt.clone(), osm.clone()],
    ] {
        fill_gaps(&mut pieces, &[], 1);
        let fills: Vec<&PlazaPiece> = pieces.iter().filter(|p| p.fill > 0).collect();
        assert_eq!(fills.len(), 1, "{fills:?}");
        assert_eq!(
            (
                fills[0].owner.as_str(),
                fills[0].rank,
                fills[0].osm,
                fills[0].fill
            ),
            ("w1", 0, true, 1)
        );
        assert_eq!(fills[0].rect, r(7.0, 0.0, 10.0, 10.0));
    }
}

#[test]
fn gap_between_two_rects_of_the_same_plaza_is_paved() {
    let mut pieces = vec![
        osm_piece("漢中街斜段", 0, r(0.0, 0.0, 10.0, 6.0)),
        osm_piece("漢中街斜段", 0, r(0.0, 10.0, 10.0, 16.0)),
    ];
    fill_gaps(&mut pieces, &[], 2);
    assert_eq!(filled(&pieces), [r(0.0, 6.0, 10.0, 10.0)]);
    assert!(pieces.iter().filter(|p| p.fill > 0).all(|p| p.fill == 2));
}

/// 兩兩之間沒有任何面積重疊（只碰到邊可以）
fn assert_pairwise_disjoint(pieces: &[PlazaPiece]) {
    for (i, a) in pieces.iter().enumerate() {
        for b in &pieces[i + 1..] {
            let overlap = a.rect.intersect(b.rect);
            assert!(
                overlap.width() <= 0.0 || overlap.height() <= 0.0,
                "{a:?} 和 {b:?} 重疊"
            );
        }
    }
}

#[test]
fn overlapping_pieces_keep_the_earlier_one_and_drop_slivers() {
    let pieces = vec![
        osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0)),
        osm_piece("w2", 1, r(5.0, 0.0, 15.0, 10.0)),
        // 扣掉 w1 之後只剩 0.005 m 的一條
        osm_piece("w3", 2, r(0.0, 0.0, 10.0, 10.005)),
    ];
    let result = disjoint(pieces);
    let kept: Vec<(&str, Rect)> = result.iter().map(|p| (p.owner.as_str(), p.rect)).collect();
    assert_eq!(
        kept,
        [
            ("w1", r(0.0, 0.0, 10.0, 10.0)),
            ("w2", r(10.0, 0.0, 15.0, 10.0)),
        ]
    );
    assert_pairwise_disjoint(&result);
}

// ============================================================================
// 錨點：碰到廣場時取最大矩形；正面與樓層
// ============================================================================

#[test]
fn largest_free_rect_avoids_every_blocker() {
    let outer = r(0.0, 0.0, 20.0, 10.0);
    let blockers = [r(0.0, 0.0, 8.0, 4.0), r(12.0, 6.0, 20.0, 10.0)];
    // 候選：x 8～20 × z 0～6（72）、x 0～12 × z 4～10（72）；x 8～12 整條、z 4～6 整條（各 40）窄得蓋不了
    assert_eq!(
        largest_free_rect(outer, &blockers),
        Some(r(0.0, 4.0, 12.0, 10.0)),
        "一樣大時取西邊的"
    );
    assert_eq!(
        largest_free_rect(outer, &[r(0.0, 0.0, 14.0, 10.0)]),
        Some(r(14.0, 0.0, 20.0, 10.0))
    );
}

#[test]
fn largest_free_rect_ties_go_west_then_north() {
    assert_eq!(
        largest_free_rect(r(0.0, 0.0, 20.0, 10.0), &[r(9.0, 0.0, 11.0, 10.0)]),
        Some(r(0.0, 0.0, 9.0, 10.0))
    );
    assert_eq!(
        largest_free_rect(r(0.0, 0.0, 10.0, 20.0), &[r(0.0, 9.0, 10.0, 11.0)]),
        Some(r(0.0, 0.0, 10.0, 9.0))
    );
    // 差 0.01 m² 以內算一樣大：東邊大 0.005 m² 還是取西邊
    assert_eq!(
        largest_free_rect(r(0.0, 0.0, 20.0, 10.0), &[r(9.0, 0.0, 10.9995, 10.0)]),
        Some(r(0.0, 0.0, 9.0, 10.0))
    );
    // 一樣大、角也一樣時取大的：東南角缺一塊，讓出東邊（99.8 m²）和讓出南邊（99.795 m²）差 0.005 m²
    assert_eq!(
        largest_free_rect(r(0.0, 0.0, 10.0, 10.0), &[r(9.98, 9.9795, 10.0, 10.0)]),
        Some(r(0.0, 0.0, 9.98, 10.0))
    );
}

#[test]
fn largest_free_rect_only_counts_rects_a_building_fits_in() {
    // 廣場蓋住西邊 34 m 的南邊 7 m：整條 40 × 3 的北緣面積最大，但窄得蓋不了，取東端 6 × 10
    assert_eq!(
        largest_free_rect(r(0.0, 5.0, 40.0, 15.0), &[r(0.0, 8.0, 34.0, 15.0)]),
        Some(r(34.0, 5.0, 40.0, 15.0))
    );
    assert_eq!(
        largest_free_rect(r(0.0, 5.0, 40.0, 15.0), &[r(0.0, 8.0, 34.5, 15.0)]),
        None,
        "東端只剩 5.5 m 寬"
    );
}

#[test]
fn no_free_rect_when_blockers_cover_everything() {
    assert_eq!(
        largest_free_rect(r(0.0, 0.0, 10.0, 10.0), &[r(-1.0, -1.0, 11.0, 11.0)]),
        None
    );
}

fn anchor_outline(id: &str, rect: Rect) -> BuildingOutline {
    BuildingOutline {
        id: id.to_string(),
        rect,
        levels: Some(4),
    }
}

/// 一條東西向的車行道：路面是 Z −5～5，南側的立面線在 Z 5
fn east_west_street() -> Vec<RoadSegmentSpec> {
    vec![super::tests_geometry::road(
        "大街",
        RoadAxis::EastWest,
        0.0,
        10.0,
        -100.0,
        100.0,
    )]
}

#[test]
fn anchor_away_from_plazas_is_placed_as_without_them() {
    let outlines = [anchor_outline("w1", r(0.0, 5.0, 18.0, 23.0))];
    let far = [osm_piece("w9", 0, r(50.0, 30.0, 70.0, 50.0))];
    assert_eq!(
        place_anchors(&outlines, &east_west_street(), &[], &far),
        place_anchors(&outlines, &east_west_street(), &[], &[])
    );
}

#[test]
fn anchor_over_a_plaza_keeps_the_largest_rect_off_it() {
    // 輪廓西邊 12 m 壓在廣場上：整邊讓出也是同一個結果，這條守的是「取最大矩形之後照樣蓋」
    let outlines = [anchor_outline("w1", r(0.0, 5.0, 30.0, 23.0))];
    let plaza = [osm_piece("w9", 0, r(-10.0, 5.0, 12.0, 30.0))];
    let lots = place_anchors(&outlines, &east_west_street(), &[], &plaza);
    assert_eq!(lots.len(), 1);
    assert_eq!(lots[0].rect, r(12.0, 5.0, 30.0, 23.0));
    assert_eq!(lots[0].facing, Side::North);
}

#[test]
fn anchor_over_a_plaza_steps_keeps_the_largest_rect_instead_of_being_shaved_away() {
    // 斜段一階一階的廣場壓在輪廓上：逐列整邊讓出會被削光，取最大矩形留下右下角
    let outlines = [anchor_outline("w1", r(0.0, 5.0, 30.0, 35.0))];
    let steps = [
        osm_piece("漢中街斜段", 0, r(-10.0, 5.0, 6.0, 11.0)),
        osm_piece("漢中街斜段", 0, r(-4.0, 11.0, 12.0, 17.0)),
        osm_piece("漢中街斜段", 0, r(2.0, 17.0, 18.0, 23.0)),
        osm_piece("漢中街斜段", 0, r(8.0, 23.0, 24.0, 29.0)),
        osm_piece("漢中街斜段", 0, r(14.0, 29.0, 30.0, 35.0)),
    ];
    let lots = place_anchors(&outlines, &east_west_street(), &[], &steps);
    assert_eq!(lots.len(), 1, "{lots:?}");
    assert!(
        lots[0].rect.width() * lots[0].rect.height() >= 12.0 * 18.0,
        "{lots:?}"
    );
    for step in &steps {
        assert!(
            !rects_overlap(lots[0].rect, step.rect),
            "{lots:?} 壓到 {step:?}"
        );
    }
}

#[test]
fn anchor_over_a_plaza_and_a_landmark_keeps_the_rest_of_its_outline() {
    // 只避廣場的最大矩形是 x 0～40 × z 5～24；地標的保留地蓋住它整個南北範圍、東西 25 m，
    // 重疊寬 25 大於深 19，整邊讓出沿南北切，把它切成 0。連保留地一起避開才留得下地標東邊那塊
    let outlines = [anchor_outline("w1", r(0.0, 5.0, 40.0, 25.0))];
    let landmark = [r(-20.0, 5.0, 25.0, 25.0)];
    let plaza = [osm_piece("w9", 0, r(-20.0, 24.0, 40.0, 30.0))];
    let lots = place_anchors(&outlines, &east_west_street(), &landmark, &plaza);
    assert_eq!(lots.len(), 1, "{lots:?}");
    assert!(!rects_overlap(lots[0].rect, landmark[0]), "{lots:?}");
    assert!(!rects_overlap(lots[0].rect, plaza[0].rect), "{lots:?}");
    assert_eq!(lots[0].rect, r(25.0, 5.0, 40.0, 23.0), "{lots:?}");
}

#[test]
fn anchor_over_a_plaza_avoids_anchors_placed_before_it() {
    // 大的先排；小的碰到廣場，最大矩形也要避開先排的那棟
    let outlines = [
        anchor_outline("w1", r(0.0, 5.0, 30.0, 23.0)),
        anchor_outline("w2", r(20.0, 5.0, 41.0, 20.0)),
    ];
    let plaza = [osm_piece("w9", 0, r(38.0, 5.0, 60.0, 30.0))];
    let lots = place_anchors(&outlines, &east_west_street(), &[], &plaza);
    assert_eq!(lots.len(), 2, "{lots:?}");
    assert!(!rects_overlap(lots[0].rect, lots[1].rect), "{lots:?}");
    assert_eq!(lots[1].rect, r(30.0, 5.0, 36.0, 20.0), "{lots:?}");
}

#[test]
fn front_counts_osm_plazas_between_asphalt_and_pedestrian_streets() {
    use super::tests_geometry::paved;
    let rect = r(0.0, 10.0, 20.0, 30.0);
    // 北面臨徒步街、東面臨廣場：廣場優先
    let segments = vec![paved("步道", RoadAxis::EastWest, 5.0, 10.0, -100.0, 100.0)];
    let plaza = [r(20.0, 0.0, 40.0, 40.0)];
    let (side, front) = front_of(rect, &segments, &plaza);
    assert_eq!((side, front), (Side::East, Front::Plaza));
    // 北面換成車行道：車行道優先
    let segments = east_west_street_at(5.0);
    let (side, front) = front_of(rect, &segments, &plaza);
    assert_eq!(side, Side::North);
    assert!(matches!(front, Front::Road(seg) if seg.street == "大街"));
}

#[test]
fn front_where_one_side_has_both_a_street_and_a_plaza_takes_the_higher_rank() {
    use super::tests_geometry::paved;
    // 北面同時離徒步街和廣場都在 2 m 內，其他三面都不臨：廣場優先
    let rect = r(0.0, 10.0, 20.0, 30.0);
    let plaza = [r(-5.0, 9.0, 25.0, 10.0)];
    let segments = vec![paved("步道", RoadAxis::EastWest, 3.0, 10.0, -100.0, 100.0)];
    assert_eq!(
        front_of(rect, &segments, &plaza),
        (Side::North, Front::Plaza)
    );
    // 換成車行道：車行道優先
    let segments = east_west_street_at(3.0);
    let (side, front) = front_of(rect, &segments, &plaza);
    assert_eq!(side, Side::North);
    assert!(matches!(front, Front::Road(seg) if seg.street == "大街"));
}

fn east_west_street_at(at: f32) -> Vec<RoadSegmentSpec> {
    vec![super::tests_geometry::road(
        "大街",
        RoadAxis::EastWest,
        at,
        10.0,
        -100.0,
        100.0,
    )]
}

#[test]
fn anchor_beside_a_forecourt_still_faces_the_street() {
    // 北面臨徒步街、南面貼著地標的前庭：前庭不算臨廣場的面（圍著前庭的是沿街的房子，正面朝街）
    use super::tests_geometry::paved;
    let segments = vec![paved("步道", RoadAxis::EastWest, 0.0, 10.0, -100.0, 100.0)];
    let forecourt = PlazaPiece {
        owner: "廟前庭".to_string(),
        rank: 1,
        osm: false,
        fill: 0,
        rect: r(0.0, 23.0, 18.0, 30.0),
    };
    let outline = anchor_outline("w1", r(0.0, 5.0, 18.0, 23.0));
    let lots = place_anchors(&[outline], &segments, &[], &[forecourt]);
    assert_eq!(lots.len(), 1);
    assert_eq!(lots[0].facing, Side::North);
}

#[test]
fn front_between_two_plazas_follows_the_fixed_side_order() {
    let rect = r(0.0, 10.0, 20.0, 30.0);
    // 西面、東面都臨廣場（東邊的比較大也不比）：照 北、南、西、東 取西
    let plazas = [r(-5.0, 0.0, 0.0, 40.0), r(20.0, -50.0, 90.0, 90.0)];
    let segments = east_west_street_at(-50.0);
    assert_eq!(
        front_of(rect, &segments, &plazas),
        (Side::West, Front::Plaza)
    );
}

#[test]
fn front_falls_back_to_the_closest_road_not_the_closest_plaza() {
    // 沒有任何一面在 2 m 內：廣場在東邊 3 m、路在北邊 4 m，取北
    let rect = r(0.0, 9.0, 20.0, 30.0);
    let segments = east_west_street_at(0.0);
    let plaza = [r(23.0, 0.0, 40.0, 40.0)];
    assert_eq!(
        front_of(rect, &segments, &plaza),
        (Side::North, Front::Nothing)
    );
}

#[test]
fn front_without_plazas_matches_street_front() {
    let rect = r(0.0, 5.0, 20.0, 30.0);
    let segments = east_west_street_at(0.0);
    let (side, street) = street_front(rect, &segments);
    let (front_side, front) = front_of(rect, &segments, &[]);
    assert_eq!(side, front_side);
    assert!(matches!((street, front), (Some(a), Front::Road(b)) if std::ptr::eq(a, b)));
}

#[test]
fn plaza_facing_buildings_without_levels_get_pedestrian_floors() {
    let floors: Vec<u32> = (0..200)
        .map(|i| default_floors(&format!("w{i}"), Front::Plaza))
        .collect();
    assert!(floors.iter().all(|f| (3..=7).contains(f)), "{floors:?}");
    assert!(
        floors.iter().any(|f| *f > 5),
        "徒步街的 3～7，不是不臨街的 3～5"
    );
}

#[test]
fn plaza_facing_anchor_without_levels_gets_pedestrian_floors() {
    let mut outline = anchor_outline("w1", r(0.0, 10.0, 18.0, 28.0));
    outline.levels = None;
    // 北面離路 5 m（不臨街）、西面貼著廣場
    let plaza = [osm_piece("w9", 0, r(-20.0, 0.0, 0.0, 40.0))];
    let lots = place_anchors(&[outline], &east_west_street(), &[], &plaza);
    assert_eq!(lots[0].facing, Side::West);
    assert_eq!(lots[0].floors, default_floors("w1", Front::Plaza));
}

// ============================================================================
// 沿廣場排街屋：立面線與街屋
// ============================================================================

/// 立面線換成好比對的 (南北向?, 線的位置, 側, 起點, 終點, 代號)
fn line_keys(lines: &[PlazaLine]) -> Vec<(bool, f32, f32, f32, f32, &str)> {
    lines
        .iter()
        .map(|l| {
            (
                l.axis == RoadAxis::NorthSouth,
                l.line,
                l.sign,
                l.from,
                l.to,
                l.owner.as_str(),
            )
        })
        .collect()
}

#[test]
fn plaza_frontage_lines_are_the_edges_that_face_open_ground() {
    // 北邊貼著路、西邊貼著地標：只剩南、東兩條，長的先排
    let pieces = [osm_piece("w9", 0, r(0.0, 0.0, 20.0, 10.0))];
    let blockers = [r(-50.0, -10.0, 50.0, 0.0), r(-10.0, 0.0, 0.0, 10.0)];
    assert_eq!(
        line_keys(&plaza_frontage_lines(&pieces, &blockers)),
        [
            (false, 10.0, 1.0, 0.0, 20.0, "w9"),
            (true, 20.0, 1.0, 0.0, 10.0, "w9"),
        ]
    );
}

#[test]
fn forecourts_are_not_frontage_lines_but_do_cover_the_osm_edge_they_touch() {
    let forecourt = PlazaPiece {
        owner: "廟前庭".to_string(),
        rank: 1,
        osm: false,
        fill: 0,
        rect: r(20.0, 0.0, 30.0, 10.0),
    };
    let pieces = [osm_piece("w9", 0, r(0.0, 0.0, 20.0, 10.0)), forecourt];
    let lines = plaza_frontage_lines(&pieces, &[]);
    // 只有 w9 的北、南、西三條：前庭自己的邊不算
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines
            .iter()
            .all(|l| l.owner == "w9" && l.to <= 20.0 + PLAZA_EPSILON),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.axis == RoadAxis::NorthSouth && l.line == 20.0),
        "東邊貼著前庭：{lines:?}"
    );
}

#[test]
fn collinear_plaza_edges_within_a_centimetre_merge_into_one_line() {
    // 南緣差 0.005 m：同一條線，位置取座標小的、代號取起點小的那段
    let pieces = [
        osm_piece("w2", 1, r(10.0, 0.0, 20.0, 10.005)),
        osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0)),
    ];
    let blockers = [
        r(-50.0, -10.0, 50.0, 0.0),
        r(-10.0, 0.0, 0.0, 20.0),
        r(20.0, 0.0, 30.0, 20.0),
    ];
    assert_eq!(
        line_keys(&plaza_frontage_lines(&pieces, &blockers)),
        [(false, 10.0, 1.0, 0.0, 20.0, "w1")]
    );
    // 落在長邊中間的短邊（差 0.008 m）併進去，不會把線截短
    let pieces = [
        osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0)),
        osm_piece("w2", 1, r(2.0, 10.0, 5.0, 10.008)),
    ];
    let blockers = [
        r(-50.0, -10.0, 50.0, 0.0),
        r(-10.0, 0.0, 0.0, 20.0),
        r(10.0, 0.0, 20.0, 20.0),
    ];
    assert_eq!(
        line_keys(&plaza_frontage_lines(&pieces, &blockers)),
        [(false, 10.0, 1.0, 0.0, 10.0, "w1")]
    );
    // 線座標比較大的那段起點比較小：位置照樣取座標小的，代號跟著起點走
    let pieces = [
        osm_piece("w1", 0, r(10.0, 0.0, 20.0, 10.0)),
        osm_piece("w2", 1, r(0.0, 0.0, 10.0, 10.005)),
    ];
    let blockers = [
        r(-50.0, -10.0, 50.0, 0.0),
        r(-10.0, 0.0, 0.0, 20.0),
        r(20.0, 0.0, 30.0, 20.0),
    ];
    assert_eq!(
        line_keys(&plaza_frontage_lines(&pieces, &blockers)),
        [(false, 10.0, 1.0, 0.0, 20.0, "w2")]
    );
    // 差 0.02 m：兩條
    let blockers = [
        r(-50.0, -10.0, 50.0, 0.0),
        r(-10.0, 0.0, 0.0, 20.0),
        r(20.0, 0.0, 30.0, 20.0),
    ];
    let pieces = [
        osm_piece("w1", 0, r(0.0, 0.0, 10.0, 10.0)),
        osm_piece("w2", 1, r(10.0, 0.0, 20.0, 10.02)),
    ];
    let lines = plaza_frontage_lines(&pieces, &blockers);
    assert_eq!(
        lines.len(),
        3,
        "南緣兩條，加上 w2 西邊伸出 w1 的 0.02 m：{lines:?}"
    );
}

#[test]
fn collinear_plaza_edges_that_join_through_a_middle_one_merge_into_one_line() {
    // 中間那塊的南緣差 0.005 m，照線座標排在兩端後面：兩端要等中間併進來才接得上
    let pieces = [
        osm_piece("w1", 0, r(0.0, 0.0, 5.0, 10.0)),
        osm_piece("w2", 1, r(5.0, 0.0, 10.0, 10.005)),
        osm_piece("w3", 2, r(10.0, 0.0, 15.0, 10.0)),
    ];
    let blockers = [
        r(-50.0, -10.0, 50.0, 0.0),
        r(-10.0, 0.0, 0.0, 20.0),
        r(15.0, 0.0, 25.0, 20.0),
    ];
    assert_eq!(
        line_keys(&plaza_frontage_lines(&pieces, &blockers)),
        [(false, 10.0, 1.0, 0.0, 15.0, "w1")]
    );
}

#[test]
fn plaza_frontage_line_lengths_are_compared_to_the_centimetre() {
    // 東西向的邊比南北向的長 5e-7：長度取到公分一樣長，南北向的先排
    let ulp_longer = f32::from_bits(6.0_f32.to_bits() + 1);
    let lines = plaza_frontage_lines(&[osm_piece("w9", 0, r(0.0, 0.0, ulp_longer, 6.0))], &[]);
    let order: Vec<(bool, f32)> = lines
        .iter()
        .map(|l| (l.axis == RoadAxis::NorthSouth, l.line))
        .collect();
    assert_eq!(
        order,
        [(true, 0.0), (true, ulp_longer), (false, 0.0), (false, 6.0)]
    );
    // 長 2 cm 就是比較長
    let lines = plaza_frontage_lines(&[osm_piece("w9", 0, r(0.0, 0.0, 6.02, 6.0))], &[]);
    assert_eq!(lines[0].axis, RoadAxis::EastWest, "{lines:?}");
}

#[test]
fn plaza_houses_face_the_plaza_and_take_pedestrian_floors() {
    let pieces = [osm_piece("w9", 0, r(0.0, 0.0, 20.0, 10.0))];
    let segments = vec![super::tests_geometry::road(
        "北街",
        RoadAxis::EastWest,
        -5.0,
        10.0,
        -100.0,
        100.0,
    )];
    let landmark = r(-10.0, 0.0, 0.0, 10.0);
    let mut blockers: Vec<Rect> = segments.iter().map(segment_rect).collect();
    blockers.push(landmark);
    let lines = plaza_frontage_lines(&pieces, &blockers);
    let taken: Vec<Rect> = pieces.iter().map(|p| p.rect).chain([landmark]).collect();
    let houses = fill_plaza_frontages(&lines, &segments, r(-100.0, -100.0, 100.0, 100.0), &taken);
    assert_ne!(houses.len(), 0);
    for house in &houses {
        let (line, label, facing) = if house.id.starts_with("廣場:w9#0南") {
            (house.rect.min.y, "南", Side::North)
        } else {
            assert!(house.id.starts_with("廣場:w9#1東"), "{house:?}");
            (house.rect.min.x, "東", Side::West)
        };
        assert_eq!(house.facing, facing, "{house:?}");
        assert!(house.id.contains(label));
        assert!((line - if facing == Side::North { 10.0 } else { 20.0 }).abs() < 1e-4);
        assert_eq!(house.floors, default_floors(&house.id, Front::Plaza));
    }
    assert!(houses.iter().any(|h| h.id == "廣場:w9#0南0"));
    assert!(houses.iter().any(|h| h.id == "廣場:w9#1東0"));
}

#[test]
fn each_step_of_a_stair_shaped_plaza_gets_at_most_one_house_per_side() {
    // 三階的斜段：豎邊（南北向）先排，踏面那一間會被豎邊那一間擋住
    let rows = [
        r(0.0, 0.0, 10.0, 6.0),
        r(6.0, 6.0, 16.0, 12.0),
        r(12.0, 12.0, 22.0, 18.0),
    ];
    let pieces: Vec<PlazaPiece> = rows
        .iter()
        .map(|rect| osm_piece("漢中街斜段", 0, *rect))
        .collect();
    let lines = plaza_frontage_lines(&pieces, &[]);
    let taken: Vec<Rect> = rows.to_vec();
    let houses = fill_plaza_frontages(&lines, &[], r(-100.0, -100.0, 100.0, 100.0), &taken);
    // 每一階兩側的豎邊各一間
    let risers = houses
        .iter()
        .filter(|h| matches!(h.facing, Side::East | Side::West))
        .count();
    assert_eq!(risers, 6, "{houses:?}");
    // 踏面（階與階之間 6 m 的東西向邊）沒有街屋
    let treads = [
        (6.0, 0.0, 6.0),
        (6.0, 10.0, 16.0),
        (12.0, 6.0, 12.0),
        (12.0, 16.0, 22.0),
    ];
    for house in &houses {
        if matches!(house.facing, Side::North | Side::South) {
            for (z, x0, x1) in treads {
                let on_tread =
                    (house.rect.min.y - z).abs() < 1e-4 || (house.rect.max.y - z).abs() < 1e-4;
                let within = house.rect.min.x >= x0 - 1e-4 && house.rect.max.x <= x1 + 1e-4;
                assert!(!(on_tread && within), "踏面上有街屋：{house:?}");
            }
        }
    }
    for (i, a) in houses.iter().enumerate() {
        for b in &houses[i + 1..] {
            assert!(!rects_overlap(a.rect, b.rect), "{a:?} 和 {b:?} 重疊");
        }
        for row in &rows {
            assert!(!rects_overlap(a.rect, *row), "{a:?} 壓到廣場");
        }
    }
}

// ============================================================================
// 整張地圖：廣場排進佈局
// ============================================================================

/// 測試地圖加一塊廣場：西邊伸進西路（路面 X −56～−44），北邊 15 m 外是中街的南側立面線（Z 5）
fn test_osm_with_plaza() -> OsmFile {
    let mut osm = super::tests::test_osm();
    osm.plazas.push(PlazaSpec {
        id: "w9".to_string(),
        name: Some("測試廣場".to_string()),
        rects: vec![rect_spec(-50.0, -20.0, 20.0, 25.0)],
    });
    osm
}

fn layout_of(osm: &OsmFile) -> MapLayout {
    MapLayout::from_files(osm, &super::tests::test_own()).expect("測試地圖要通過檢查")
}

/// 廣場不壓路、不壓建築，彼此也不重疊
fn assert_plazas_lie_on_open_ground(layout: &MapLayout) {
    assert_pairwise_disjoint(&layout.plazas);
    for piece in &layout.plazas {
        for seg in &layout.segments {
            assert!(
                !rects_overlap(piece.rect, segment_rect(seg)),
                "{piece:?} 壓到路 {}",
                seg.street
            );
        }
        for building in layout.solid_buildings() {
            assert!(
                !rects_overlap(piece.rect, building.rect()),
                "{piece:?} 壓到 {}",
                building.name
            );
        }
    }
}

#[test]
fn plaza_is_clipped_to_the_road_and_kept_off_buildings() {
    let layout = layout_of(&test_osm_with_plaza());
    assert_plazas_lie_on_open_ground(&layout);
    let osm: Vec<&PlazaPiece> = layout
        .plazas
        .iter()
        .filter(|p| p.owner == "w9" && p.fill == 0)
        .collect();
    assert_eq!(osm.len(), 1, "{osm:?}");
    assert_eq!(
        osm[0].rect,
        r(-44.0, 20.0, -20.0, 25.0),
        "西邊退到西路的路緣"
    );
}

#[test]
fn ground_left_between_a_plaza_and_the_buildings_beside_it_is_paved_after_they_are_placed() {
    // 廣場南邊的街屋進深縮到整開間、東邊隔著貼路樓的後巷才是中街的街屋：
    // 和廣場之間都留下不到 6 m 的縫，建築排完才看得到；小廟前庭和東路的街屋之間也是
    let layout = layout_of(&test_osm_with_plaza());
    let second: Vec<&PlazaPiece> = layout.plazas.iter().filter(|p| p.fill == 2).collect();
    let owners = |owner: &str| second.iter().filter(|p| p.owner == owner).count();
    assert!(owners("w9") > 0 && owners("小廟前庭") > 0, "{second:?}");
    for piece in &second {
        assert_eq!(
            piece.osm,
            piece.owner == "w9",
            "縫跟著主人算不算 OSM：{piece:?}"
        );
        let touches_a_building = layout.solid_buildings().any(|b| {
            let gap = b.rect().inflate(PLAZA_EPSILON).intersect(piece.rect);
            gap.width() > 0.0 && gap.height() > 0.0
        });
        assert!(touches_a_building, "{piece:?} 旁邊沒有建築");
    }
}

#[test]
fn ground_between_a_plaza_and_the_map_edge_is_paved() {
    // 東路以東的廣場離地圖東緣 4 m：地圖邊界也算貼著的東西，中間的縫補成廣場
    let mut osm = test_osm_with_plaza();
    osm.plazas
        .push(plaza_spec("w8", &[rect_spec(80.0, 96.0, -20.0, -10.0)]));
    let layout = layout_of(&osm);
    let fills: Vec<Rect> = layout
        .plazas
        .iter()
        .filter(|p| p.owner == "w8" && p.fill == 1)
        .map(|p| p.rect)
        .collect();
    assert_eq!(fills, [r(96.0, -20.0, 100.0, -10.0)]);
}

#[test]
fn forecourt_runs_from_the_face_to_the_street_it_faces_on_every_side() {
    use super::tests_geometry::road;
    let rect = r(20.0, 20.0, 30.0, 30.0);
    let east_west = [
        road("北街", RoadAxis::EastWest, 5.0, 10.0, -100.0, 100.0),
        road("南街", RoadAxis::EastWest, 45.0, 10.0, -100.0, 100.0),
    ];
    let north_south = [
        road("西街", RoadAxis::NorthSouth, 5.0, 10.0, -100.0, 100.0),
        road("東街", RoadAxis::NorthSouth, 45.0, 10.0, -100.0, 100.0),
    ];
    let [north, south] = east_west.each_ref().map(segment_rect);
    let [west, east] = north_south.each_ref().map(segment_rect);
    assert_eq!(
        forecourt(rect, Side::North, &east_west),
        r(20.0, north.max.y, 30.0, 20.0)
    );
    assert_eq!(
        forecourt(rect, Side::South, &east_west),
        r(20.0, 30.0, 30.0, south.min.y)
    );
    assert_eq!(
        forecourt(rect, Side::West, &north_south),
        r(west.max.x, 20.0, 20.0, 30.0)
    );
    assert_eq!(
        forecourt(rect, Side::East, &north_south),
        r(30.0, 20.0, east.min.x, 30.0)
    );
}

#[test]
fn forecourts_of_set_back_landmarks_are_paved_unless_shallower_than_a_metre() {
    // 小廟正面（南）離中街 10 m、測試大樓正面（北）離中街 5 m
    let layout = super::tests::test_layout();
    let court = |layout: &MapLayout, owner: &str| -> Vec<Rect> {
        layout
            .plazas
            .iter()
            .filter(|p| p.owner == owner && p.fill == 0)
            .map(|p| p.rect)
            .collect()
    };
    assert_eq!(court(&layout, "小廟前庭"), [r(10.0, -15.0, 20.0, -5.0)]);
    assert_eq!(court(&layout, "測試大樓前庭"), [r(10.0, 5.0, 34.0, 10.0)]);
    assert!(
        layout.plazas.iter().all(|p| !p.osm),
        "測試地圖本身沒有 OSM 廣場"
    );
    // 前庭排在 OpenStreetMap 的廣場後面：縫兩邊一邊是 OSM、一邊是前庭時算 OSM 那一塊
    let layout = layout_of(&test_osm_with_plaza());
    let ranks = |osm: bool| {
        layout
            .plazas
            .iter()
            .filter(move |p| p.osm == osm)
            .map(|p| p.rank)
    };
    let last_osm = ranks(true).max().expect("有 OSM 廣場");
    assert!(
        ranks(false).all(|rank| rank > last_osm),
        "{:?}",
        layout.plazas
    );
    // 測試大樓往北移到離中街 0.5 m：太淺，不算廣場
    let mut osm = super::tests::test_osm();
    osm.landmarks[0].rect.min_z = 5.5;
    let layout = layout_of(&osm);
    assert_eq!(court(&layout, "測試大樓前庭"), []);
    assert_eq!(court(&layout, "小廟前庭"), [r(10.0, -15.0, 20.0, -5.0)]);
}

#[test]
fn anchor_overlapping_a_plaza_gives_it_up_in_the_layout() {
    // 錨點正面朝南臨南街，背面 5 m 壓在廣場上：進深 21 剛好是整開間，只縮到整開間還是壓到，要取最大矩形讓出廣場
    let mut osm = test_osm_with_plaza();
    osm.buildings.push(OutlineSpec {
        id: "w3".to_string(),
        rect: rect_spec(-40.0, -24.0, 20.0, 41.0),
        levels: Some(3),
    });
    let layout = layout_of(&osm);
    assert_plazas_lie_on_open_ground(&layout);
    let anchor = layout
        .street_buildings
        .iter()
        .find(|b| b.name == "w3")
        .expect("錨點讓出廣場後還在");
    assert_eq!(anchor.facing, Side::South);
    assert!(anchor.rect().min.y >= 25.0 - PLAZA_EPSILON, "{anchor:?}");
}

// ============================================================================
// 西門町的真實資料
// ============================================================================

/// 廣場外框外側 0.3 m 還是空地的一段：沿著哪條線（南北向的線比 x、東西向的比 z）、從哪到哪、屬於哪一塊
#[derive(Debug, Clone, PartialEq)]
struct OpenRun {
    north_south: bool,
    line: f32,
    from: f32,
    to: f32,
    owner: String,
}

/// 每塊廣場矩形每一邊往外 0.3 m 的那條線上，不在任何廣場、路、建築、公園、地標保留範圍（後巷、前庭）
/// 或地圖邊界外的段落；同一條線（差 1 cm 以內）上相連的段合併
fn open_runs_around_plazas(layout: &MapLayout) -> Vec<OpenRun> {
    const OUT: f32 = 0.3;
    let bounds = layout.pedestrian_area();
    let covers: Vec<Rect> = layout
        .plazas
        .iter()
        .map(|p| p.rect)
        .chain(layout.segments.iter().map(segment_rect))
        .chain(layout.solid_buildings().map(PlacedBuilding::rect))
        .chain([layout.footprint("電影公園")])
        .chain(
            layout
                .buildings
                .iter()
                .map(|b| kept_clear_around(b.rect(), b.facing, &layout.segments)),
        )
        .chain(outside_of(bounds))
        .collect();
    let mut runs = Vec::new();
    for piece in &layout.plazas {
        let r = piece.rect;
        for side in Side::ALL {
            let (north_south, line, from, to) = match side {
                Side::North => (false, r.min.y - OUT, r.min.x, r.max.x),
                Side::South => (false, r.max.y + OUT, r.min.x, r.max.x),
                Side::West => (true, r.min.x - OUT, r.min.y, r.max.y),
                Side::East => (true, r.max.x + OUT, r.min.y, r.max.y),
            };
            let mut open = vec![(from, to)];
            for c in &covers {
                let (across, along) = if north_south {
                    ((c.min.x, c.max.x), (c.min.y, c.max.y))
                } else {
                    ((c.min.y, c.max.y), (c.min.x, c.max.x))
                };
                if line < across.0 || line > across.1 {
                    continue;
                }
                open = open
                    .into_iter()
                    .flat_map(|(a, b)| [(a, b.min(along.0)), (a.max(along.1), b)])
                    .filter(|(a, b)| b - a > 1e-4)
                    .collect();
            }
            runs.extend(open.into_iter().map(|(from, to)| OpenRun {
                north_south,
                line,
                from,
                to,
                owner: piece.owner.clone(),
            }));
        }
    }
    runs.sort_by(|a, b| {
        (a.north_south, a.line, a.from)
            .partial_cmp(&(b.north_south, b.line, b.from))
            .expect("座標是有限數")
    });
    let mut merged: Vec<OpenRun> = Vec::new();
    for run in runs {
        match merged.last_mut() {
            Some(last)
                if last.north_south == run.north_south
                    && (last.line - run.line).abs() <= PLAZA_EPSILON
                    && run.from <= last.to + PLAZA_EPSILON =>
            {
                last.to = last.to.max(run.to);
            }
            _ => merged.push(run),
        }
    }
    merged
}

#[test]
fn ximending_lays_out_every_plaza_and_forecourt_on_open_ground() {
    let layout = ximending_layout();
    assert_plazas_lie_on_open_ground(&layout);
    let has = |owner: &str| {
        layout
            .plazas
            .iter()
            .any(|p| p.owner == owner && p.fill == 0)
    };
    for id in [
        "w222078687",
        "w222080304",
        "w232326526",
        "w281128895",
        "w453295747",
        "w522076066",
        "w527996173",
        "漢中街斜段",
    ] {
        assert!(has(id), "{id} 沒排出來");
    }
    for name in ["西門紅樓", "台北天后宮", "西門町派出所"] {
        assert!(has(&format!("{name}前庭")), "沒有{name}前庭");
        // 正面中點往外 0.5 m 是廣場（紅樓正面前那一條和紅樓四周重疊，算排在前面的紅樓四周）
        let front = layout.building(name).front_point(0.5);
        assert!(
            layout.plazas.iter().any(|p| p.rect.contains(front)),
            "{name}正面外不是廣場"
        );
    }
    // 萬年大樓正面離立面線 0.2 m，其他地標貼著立面線：都不算前庭
    let courts = layout
        .plazas
        .iter()
        .filter(|p| !p.osm && p.fill == 0)
        .count();
    assert_eq!(courts, 3, "{:?}", layout.plazas);
    assert!(
        layout
            .plazas
            .iter()
            .all(|p| p.rect.width().min(p.rect.height()) > PLAZA_EPSILON),
        "有比 1 cm 薄的碎片"
    );
}

#[test]
fn ground_left_open_around_ximending_plazas_is_too_narrow_for_a_house() {
    // 廣場外框外側 0.3 m 還是空地的每一段都蓋不下一間（每一段為什麼留，寫在設計文件「徒步廣場」那一節）
    let layout = ximending_layout();
    let runs = open_runs_around_plazas(&layout);
    let wide: Vec<&OpenRun> = runs
        .iter()
        .filter(|r| r.to - r.from >= MIN_LOT_SIDE)
        .collect();
    assert!(wide.is_empty(), "{wide:#?}");
}

#[test]
fn the_anchor_south_of_the_red_house_keeps_the_ground_east_of_it() {
    // 只避開廣場的最大矩形會整片壓在紅樓的保留地上，再被整邊讓出切成 0；連保留範圍一起避開，它留在紅樓東側
    let layout = ximending_layout();
    let red_house = layout.building("西門紅樓").rect();
    let anchor = layout
        .street_buildings
        .iter()
        .find(|b| b.name == "w519336672")
        .expect("w519336672 還在");
    let rect = anchor.rect();
    assert!(rect.min.x >= red_house.max.x, "{rect:?} 不在紅樓東側");
    assert!(rect.width() * rect.height() > 400.0, "{rect:?}");
}

#[test]
fn ximending_houses_beside_plazas_face_them() {
    let layout = ximending_layout();
    let houses: Vec<&PlacedBuilding> = layout
        .street_buildings
        .iter()
        .filter(|b| b.name.starts_with("廣場:"))
        .collect();
    // 編號釘住：立面線的範圍、順序一改（例如貼著路的邊也算成立面線），線的序號就會跟著變
    let mut ids: Vec<&str> = houses.iter().map(|b| b.name.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        [
            "廣場:w453295747#0南0",
            "廣場:w522076066#1西0",
            "廣場:w527996173#7北0",
            "廣場:漢中街斜段#13西0",
        ]
    );
    let in_plaza = |p: Vec2| {
        let osm = layout.plazas.iter().filter(|q| q.osm && q.fill <= 1);
        osm.map(|q| q.rect).any(|r| r.contains(p))
    };
    for house in houses {
        // 正面的兩端（各往內 0.1 m）與中點，往外 5 cm 都在 OpenStreetMap 來源的廣場裡
        let rect = house.rect();
        let out = house.facing.outward();
        let along = Vec2::new(-out.y, out.x);
        let half = (rect.half_size() * along).length() - 0.1;
        let centre = face_center(rect, house.facing) + out * 0.05;
        for p in [centre - along * half, centre, centre + along * half] {
            assert!(in_plaza(p), "{} 的正面 {p} 前面不是廣場", house.name);
        }
    }
}
