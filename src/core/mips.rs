//! 貼圖的縮小層（mip）。Bevy 不會在執行期自動產生，要自己算好接在原圖後面

/// 把 width × height 的 RGBA8 縮成一半：每 2 × 2 個像素取平均（四捨五入）。
/// 寬或高是奇數時，最後一欄、最後一列不算進去
pub fn halve_rgba(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (width, half_width, half_height) =
        (width as usize, (width / 2) as usize, (height / 2) as usize);
    let mut out = Vec::with_capacity(half_width * half_height * 4);
    for row in 0..half_height {
        for col in 0..half_width {
            for channel in 0..4 {
                let at = |dx: usize, dy: usize| {
                    u32::from(src[((2 * row + dy) * width + 2 * col + dx) * 4 + channel])
                };
                let sum = at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1);
                #[allow(clippy::cast_possible_truncation)]
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_averages_two_by_two_blocks() {
        // 2×2：黑、白、黑、白 → 1×1 的灰（127.5 進位成 128）
        let src = [
            0, 0, 0, 255, 255, 255, 255, 255, //
            0, 0, 0, 255, 255, 255, 255, 255,
        ];
        assert_eq!(halve_rgba(&src, 2, 2), vec![128, 128, 128, 255]);
        // 平均 0.25 捨去、0.5 進位
        let dim = [1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(halve_rgba(&dim, 2, 2), vec![0, 1, 0, 0]);
    }

    #[test]
    fn halving_keeps_quadrants_in_place() {
        // 4×4 的四個象限各一色 → 2×2 每格對應原本的象限（抓列寬、x／y 對調之類的索引錯誤）
        const RED: [u8; 4] = [255, 0, 0, 255];
        const GREEN: [u8; 4] = [0, 255, 0, 255];
        const BLUE: [u8; 4] = [0, 0, 255, 255];
        const WHITE: [u8; 4] = [255, 255, 255, 255];
        let mut src = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                let color = match (x < 2, y < 2) {
                    (true, true) => RED,
                    (false, true) => GREEN,
                    (true, false) => BLUE,
                    (false, false) => WHITE,
                };
                src.extend_from_slice(&color);
            }
        }
        assert_eq!(halve_rgba(&src, 4, 4), [RED, GREEN, BLUE, WHITE].concat());
    }

    /// 每個像素的 R 是它的編號 × 10，其他通道固定
    fn numbered(width: u32, height: u32) -> Vec<u8> {
        (0..width * height)
            .flat_map(|i| [u8::try_from(i * 10).expect("編號夠小"), 7, 9, 255])
            .collect()
    }

    #[test]
    fn halving_works_on_pictures_that_are_not_square() {
        // 4 × 2：R 是 0 10 20 30 ／ 40 50 60 70 → 2 × 1：(0+10+40+50)/4 = 25、(20+30+60+70)/4 = 45
        assert_eq!(
            halve_rgba(&numbered(4, 2), 4, 2),
            vec![25, 7, 9, 255, 45, 7, 9, 255]
        );
        // 2 × 4：R 是 0 10 ／ 20 30 ／ 40 50 ／ 60 70 → 1 × 2：15、55
        assert_eq!(
            halve_rgba(&numbered(2, 4), 2, 4),
            vec![15, 7, 9, 255, 55, 7, 9, 255]
        );
    }

    #[test]
    fn halving_drops_the_odd_last_column_and_row() {
        // 5 × 3：R 是 0…40 ／ 50…90 ／ 100…140 → 2 × 1：(0+10+50+60)/4 = 30、(20+30+70+80)/4 = 50
        assert_eq!(
            halve_rgba(&numbered(5, 3), 5, 3),
            vec![30, 7, 9, 255, 50, 7, 9, 255]
        );
    }
}
