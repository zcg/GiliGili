use video_frame::yuv::{Color, Hdr10, Matrix, Primaries, Range, Transfer};

#[repr(C)]
pub(super) struct Description {
    primaries: u32,
    transfer: u32,
    matrix: u32,
    range: u32,
    chroma_x: f32,
    chroma_y: f32,
    mastering_primaries: [f32; 8],
    min_luma: f32,
    max_luma: f32,
    max_cll: f32,
    max_fall: f32,
}

impl Description {
    pub(super) fn color(&self, allow_hlg: bool) -> Option<Color> {
        if ![self.chroma_x, self.chroma_y]
            .into_iter()
            .all(|offset| (-0.5..=0.5).contains(&offset))
        {
            return None;
        }
        let primaries = match self.primaries {
            1 => Primaries::Bt709,
            2 => Primaries::Bt2020,
            3 => Primaries::Bt601_525,
            4 => Primaries::Bt601_625,
            _ => return None,
        };
        let transfer = match self.transfer {
            1 => Transfer::Bt1886,
            2 => Transfer::Pq,
            3 => Transfer::Srgb,
            4 => Transfer::Gamma22,
            5 if allow_hlg => Transfer::Hlg,
            _ => return None,
        };
        let matrix = match self.matrix {
            1 => Matrix::Bt709,
            2 => Matrix::Bt2020,
            3 => Matrix::Bt601,
            _ => return None,
        };
        if matches!(transfer, Transfer::Pq | Transfer::Hlg)
            && (matrix != Matrix::Bt2020 || primaries != Primaries::Bt2020)
        {
            return None;
        }
        let range = match self.range {
            1 => Range::Limited,
            2 => Range::Full,
            _ => return None,
        };
        Some(Color {
            primaries,
            transfer,
            matrix,
            range,
            chroma_offset: [self.chroma_x, self.chroma_y],
            hdr: Hdr10 {
                mastering_primaries: self.mastering_primaries,
                min_luma: self.min_luma,
                max_luma: self.max_luma,
                max_cll: self.max_cll,
                max_fall: self.max_fall,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn description(primaries: u32, transfer: u32, matrix: u32, range: u32) -> Description {
        Description {
            primaries,
            transfer,
            matrix,
            range,
            chroma_x: -0.25,
            chroma_y: 0.0,
            mastering_primaries: [0.708, 0.292, 0.17, 0.797, 0.131, 0.046, 0.3127, 0.329],
            min_luma: 0.005,
            max_luma: 1000.0,
            max_cll: 800.0,
            max_fall: 400.0,
        }
    }

    #[test]
    fn description_matches_c_abi_layout() {
        assert_eq!(std::mem::size_of::<Description>(), 72);
        assert_eq!(std::mem::align_of::<Description>(), 4);
    }

    #[test]
    fn bt709_sdr_maps_consistently_regardless_of_hlg_policy() -> Result<(), &'static str> {
        let desc = description(1, 1, 1, 1);
        for allow_hlg in [true, false] {
            let color = desc.color(allow_hlg).ok_or("expected BT.709 color")?;
            assert_eq!(color.primaries, Primaries::Bt709);
            assert_eq!(color.transfer, Transfer::Bt1886);
            assert_eq!(color.matrix, Matrix::Bt709);
            assert_eq!(color.range, Range::Limited);
            assert_eq!(color.chroma_offset, [-0.25, 0.0]);
        }
        let full_srgb = description(1, 3, 1, 2).color(false).ok_or("expected sRGB color")?;
        assert_eq!(full_srgb.transfer, Transfer::Srgb);
        assert_eq!(full_srgb.range, Range::Full);
        Ok(())
    }

    #[test]
    fn bt2020_pq_preserves_hdr10_metadata_and_requires_bt2020_space() -> Result<(), &'static str> {
        let desc = description(2, 2, 2, 1);
        for allow_hlg in [true, false] {
            let color = desc.color(allow_hlg).ok_or("expected BT.2020 PQ color")?;
            assert_eq!(color.primaries, Primaries::Bt2020);
            assert_eq!(color.transfer, Transfer::Pq);
            assert_eq!(color.matrix, Matrix::Bt2020);
            assert_eq!(color.range, Range::Limited);
            assert_eq!(color.hdr.mastering_primaries, desc.mastering_primaries);
            assert_eq!(color.hdr.min_luma, 0.005);
            assert_eq!(color.hdr.max_luma, 1000.0);
            assert_eq!(color.hdr.max_cll, 800.0);
            assert_eq!(color.hdr.max_fall, 400.0);
        }
        assert!(description(1, 2, 2, 1).color(true).is_none());
        assert!(description(2, 2, 1, 1).color(false).is_none());
        Ok(())
    }

    #[test]
    fn hlg_is_accepted_when_allowed_and_rejected_for_macos_policy() -> Result<(), &'static str> {
        let desc = description(2, 5, 2, 1);
        let linux_color = desc.color(true).ok_or("expected BT.2020 HLG color")?;
        assert_eq!(linux_color.primaries, Primaries::Bt2020);
        assert_eq!(linux_color.transfer, Transfer::Hlg);
        assert_eq!(linux_color.matrix, Matrix::Bt2020);
        assert!(desc.color(false).is_none());
        assert!(description(1, 5, 2, 1).color(true).is_none());
        assert!(description(2, 5, 1, 1).color(true).is_none());
        Ok(())
    }

    #[test]
    fn rejects_invalid_chroma_offsets_and_unknown_codes() {
        let mut out_of_range = description(1, 1, 1, 1);
        out_of_range.chroma_x = 0.51;
        assert!(out_of_range.color(true).is_none());
        out_of_range.chroma_x = f32::NAN;
        assert!(out_of_range.color(false).is_none());
        assert!(description(0, 1, 1, 1).color(true).is_none());
        assert!(description(1, 6, 1, 1).color(true).is_none());
        assert!(description(1, 1, 0, 1).color(true).is_none());
        assert!(description(1, 1, 1, 0).color(true).is_none());
    }
}
