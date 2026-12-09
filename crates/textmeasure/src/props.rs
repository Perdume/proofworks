//! Per-code-point properties from the generated tables (one u32 word each).
//!
//! The bit layout is documented in research/textmeasure/gen_tables.py.

use crate::tables::{BLOCK_SHIFT, PROPS, STAGE1, STAGE2};

/// Grapheme_Cluster_Break values in the order gen_tables.py numbers them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gcb {
    Other,
    Cr,
    Lf,
    Control,
    Extend,
    Zwj,
    RegionalIndicator,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    Lv,
    Lvt,
}

const GCB: [Gcb; 14] = [
    Gcb::Other,
    Gcb::Cr,
    Gcb::Lf,
    Gcb::Control,
    Gcb::Extend,
    Gcb::Zwj,
    Gcb::RegionalIndicator,
    Gcb::Prepend,
    Gcb::SpacingMark,
    Gcb::L,
    Gcb::V,
    Gcb::T,
    Gcb::Lv,
    Gcb::Lvt,
];

/// Indic_Conjunct_Break.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum InCb {
    None,
    Linker,
    Consonant,
    Extend,
}

/// General_Category, reduced to the values `scan` needs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gc {
    Other,
    Cc,
    Cf,
    Zs,
    Zl,
    Zp,
    Co,
    Cn,
    Cs,
}

const GC: [Gc; 9] = [Gc::Other, Gc::Cc, Gc::Cf, Gc::Zs, Gc::Zl, Gc::Zp, Gc::Co, Gc::Cn, Gc::Cs];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Props(u32);

#[inline]
pub(crate) fn props(c: char) -> Props {
    props_u32(c as u32)
}

#[inline]
pub(crate) fn props_u32(cp: u32) -> Props {
    let block = STAGE1[(cp >> BLOCK_SHIFT) as usize] as usize;
    let mask = (1usize << BLOCK_SHIFT) - 1;
    Props(PROPS[STAGE2[(block << BLOCK_SHIFT) | (cp as usize & mask)] as usize])
}

impl Props {
    #[inline]
    pub(crate) fn gcb(self) -> Gcb {
        GCB[(self.0 & 0xF) as usize]
    }
    #[inline]
    pub(crate) fn ext_pict(self) -> bool {
        self.0 & (1 << 4) != 0
    }
    #[inline]
    pub(crate) fn incb(self) -> InCb {
        match (self.0 >> 5) & 3 {
            1 => InCb::Linker,
            2 => InCb::Consonant,
            3 => InCb::Extend,
            _ => InCb::None,
        }
    }
    /// wcwidth class: 0 one cell, 1 zero, 2 two cells, 3 control.
    #[inline]
    fn width_class(self) -> u32 {
        (self.0 >> 7) & 3
    }
    /// Python wcwidth 0.8.3 `wcwidth()` of this code point: -1, 0, 1 or 2.
    #[inline]
    pub(crate) fn wcwidth(self, ambiguous_wide: bool) -> i8 {
        match self.width_class() {
            0 => {
                if ambiguous_wide && self.0 & (1 << 9) != 0 {
                    2
                } else {
                    1
                }
            }
            1 => 0,
            2 => 2,
            _ => -1,
        }
    }
    #[inline]
    pub(crate) fn vs16_widens(self) -> bool {
        self.0 & (1 << 10) != 0
    }
    #[inline]
    pub(crate) fn vs15_narrows(self) -> bool {
        self.0 & (1 << 11) != 0
    }
    #[inline]
    pub(crate) fn spacing_mark_mc(self) -> bool {
        self.0 & (1 << 12) != 0
    }
    #[inline]
    pub(crate) fn virama(self) -> bool {
        self.0 & (1 << 13) != 0
    }
    #[inline]
    pub(crate) fn gc(self) -> Gc {
        GC[((self.0 >> 14) & 0xF) as usize]
    }
    #[inline]
    pub(crate) fn default_ignorable(self) -> bool {
        self.0 & (1 << 18) != 0
    }
    #[inline]
    pub(crate) fn bidi_control(self) -> bool {
        self.0 & (1 << 19) != 0
    }
    #[inline]
    pub(crate) fn variation_selector(self) -> bool {
        self.0 & (1 << 20) != 0
    }
    #[inline]
    pub(crate) fn noncharacter(self) -> bool {
        self.0 & (1 << 22) != 0
    }
    /// Has an emoji or text variation sequence (emoji-variation-sequences.txt).
    #[inline]
    pub(crate) fn variation_base(self) -> bool {
        self.0 & (1 << 23) != 0
    }
}

/// Regional indicator symbols U+1F1E6..U+1F1FF.
#[inline]
pub(crate) fn is_regional_indicator(cp: u32) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&cp)
}

/// Emoji modifiers (Fitzpatrick skin tones) U+1F3FB..U+1F3FF.
#[inline]
pub(crate) fn is_fitzpatrick(cp: u32) -> bool {
    (0x1F3FB..=0x1F3FF).contains(&cp)
}
