//! 整個路網的標線：車道線、雙黃線、邊線加停止線

use super::geometry::JUNCTION_EPSILON;
use super::layout::MapLayout;
use super::signal_sites::Approach;
use super::surfaces::{lane_markings, Marking, MarkingColor};

impl MapLayout {
    /// 整個路網的標線：車道線、雙黃線、邊線（號誌點的斑馬線到停止線之間整個路寬不畫），加上停止線。
    /// 不畫的範圍套到那條路上同一個方向、同一條中線的每一段：路段中間的號誌在路段接縫旁時也切得到
    pub fn lane_markings(&self) -> Vec<Marking> {
        let sites = self.signal_sites();
        let gaps: Vec<(usize, (f32, f32))> = sites
            .iter()
            .flat_map(|site| &site.gaps)
            .flat_map(|gap| {
                self.segments
                    .iter()
                    .enumerate()
                    .filter(|(_, seg)| {
                        seg.axis == gap.axis && (seg.at - gap.road_at).abs() < JUNCTION_EPSILON
                    })
                    .map(|(i, _)| (i, gap.along))
            })
            .collect();
        let mut markings = lane_markings(&self.segments, &self.sections, &self.crossings, &gaps);
        markings.extend(
            sites
                .iter()
                .flat_map(|site| &site.approaches)
                .flat_map(Approach::stop_lines)
                .map(|rect| Marking {
                    rect,
                    color: MarkingColor::White,
                }),
        );
        markings
    }
}
