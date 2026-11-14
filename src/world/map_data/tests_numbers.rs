//! 地圖資料的數值檢查：NaN 與無限大也要在讀檔時報錯，並指出是哪一筆

use super::tests::assert_osm_error;

#[test]
fn rejects_non_finite_segment_ends() {
    // 「起點要小於終點」寫成 from >= to 的話，NaN 比較永遠是 false，會被放過
    for (road, from, to, needle) in [
        (6, f32::NAN, 5.0, "路段 #6（短街）：起點"),
        (6, -44.0, f32::NAN, "路段 #6（短街）：起點"),
        (6, f32::NEG_INFINITY, 5.0, "路段 #6（短街）：起點"),
        (0, -100.0, f32::INFINITY, "路段 #0（西路）：起點"),
    ] {
        assert_osm_error(
            |osm| {
                osm.roads[road].from = from;
                osm.roads[road].to = to;
            },
            needle,
        );
    }
}

#[test]
fn rejects_non_finite_segment_width() {
    for (road, width, needle) in [
        (6, f32::NAN, "路段 #6（短街）：寬度"),
        (0, f32::INFINITY, "路段 #0（西路）：寬度"),
    ] {
        assert_osm_error(|osm| osm.roads[road].width = width, needle);
    }
}

#[test]
fn rejects_non_finite_segment_position() {
    assert_osm_error(|osm| osm.roads[6].at = f32::NAN, "路段 #6（短街）：位置");
}

#[test]
fn rejects_non_finite_bounds() {
    assert_osm_error(|osm| osm.bounds.max_x = f32::INFINITY, "邊界：");
}

#[test]
fn rejects_non_finite_footprint() {
    assert_osm_error(
        |osm| osm.landmarks[3].rect.min_z = f32::NAN,
        "輪廓 #3（公園）：min 必須小於 max",
    );
}
