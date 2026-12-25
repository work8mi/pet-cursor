use crate::math::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetSpecies {
    Cat,
    Dog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetCoat {
    OrangeCat,
    TabbyCat,
    HuskyDog,
    CorgiDog,
    /// Hidden Easter Egg: 老吴猫 (iconic black-and-white cow cat with middle-part bangs & airplane ears)
    LaoWuCat,
}

impl PetCoat {
    pub const ALL: [PetCoat; 5] = [
        PetCoat::OrangeCat,
        PetCoat::TabbyCat,
        PetCoat::HuskyDog,
        PetCoat::CorgiDog,
        PetCoat::LaoWuCat,
    ];

    pub fn species(self) -> PetSpecies {
        match self {
            PetCoat::OrangeCat | PetCoat::TabbyCat | PetCoat::LaoWuCat => PetSpecies::Cat,
            PetCoat::HuskyDog | PetCoat::CorgiDog => PetSpecies::Dog,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PetCoat::OrangeCat => "ORANGE CAT",
            PetCoat::TabbyCat => "LI HUA CAT",
            PetCoat::HuskyDog => "HUSKY",
            PetCoat::CorgiDog => "CORGI",
            PetCoat::LaoWuCat => "LAO WU CAT",
        }
    }

    pub fn cn_name(self) -> &'static str {
        match self {
            PetCoat::OrangeCat => "橘猫",
            PetCoat::TabbyCat => "狸花猫",
            PetCoat::HuskyDog => "哈士奇",
            PetCoat::CorgiDog => "柯基",
            PetCoat::LaoWuCat => "老吴猫 (彩蛋)",
        }
    }

    pub fn speech_text(self) -> &'static str {
        match self {
            PetCoat::LaoWuCat => "老吴!",
            _ => match self.species() {
                PetSpecies::Cat => "喵!",
                PetSpecies::Dog => "汪!",
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct CoatPalette {
    pub primary: Rgb,
    pub secondary: Rgb,            // belly, chest ruff, muzzle, white socks
    pub ear_outer: Rgb,            // outer ear coat
    pub ear_inner: Rgb,            // soft pink/cream inner ear
    pub stripe: Option<Rgb>,       // tabby back & tail stripes
    pub forehead_m: Option<Rgb>,   // classic tabby forehead "M" mark
    pub eye_iris: Rgb,
    pub eye_pupil: Rgb,
    pub nose: Rgb,
    pub collar: Option<Rgb>,
    pub has_eyebrows: bool,
    pub has_light_muzzle: bool,
    pub has_light_paws: bool,
    pub has_light_tail_tip: bool,
    pub husky_mask: bool,
    pub corgi_blaze: bool,
    pub laowu_markings: bool,
    pub outline_rim: Option<Rgb>,
}

impl PetCoat {
    pub fn palette(self) -> CoatPalette {
        match self {
            // 橘猫：圆润大橘，暖橘底毛 + 经典深橘虎斑/M额纹 + 奶油胸腹白手套 + 琥珀金瞳
            PetCoat::OrangeCat => CoatPalette {
                primary: Rgb::new(238, 148, 56),
                secondary: Rgb::new(252, 236, 208),
                ear_outer: Rgb::new(224, 128, 42),
                ear_inner: Rgb::new(246, 178, 168),
                stripe: Some(Rgb::new(186, 90, 24)),
                forehead_m: Some(Rgb::new(178, 82, 20)),
                eye_iris: Rgb::new(248, 198, 58),
                eye_pupil: Rgb::new(24, 20, 18),
                nose: Rgb::new(236, 128, 126),
                collar: None,
                has_eyebrows: false,
                has_light_muzzle: true,
                has_light_paws: true,
                has_light_tail_tip: true,
                husky_mask: false,
                corgi_blaze: false,
                laowu_markings: false,
                outline_rim: None,
            },
            // 狸花猫：经典中华田园狸花，银灰暖棕底毛 + 鲜明炭黑虎斑环纹 + 黑M额纹 + 翠绿大眼
            PetCoat::TabbyCat => CoatPalette {
                primary: Rgb::new(152, 142, 128),
                secondary: Rgb::new(238, 234, 224),
                ear_outer: Rgb::new(98, 92, 84),
                ear_inner: Rgb::new(220, 174, 168),
                stripe: Some(Rgb::new(38, 36, 40)),
                forehead_m: Some(Rgb::new(34, 32, 36)),
                eye_iris: Rgb::new(164, 214, 78),
                eye_pupil: Rgb::new(20, 22, 20),
                nose: Rgb::new(182, 114, 108),
                collar: None,
                has_eyebrows: false,
                has_light_muzzle: true,
                has_light_paws: true,
                has_light_tail_tip: false,
                husky_mask: false,
                corgi_blaze: false,
                laowu_markings: false,
                outline_rim: None,
            },
            // 哈士奇：冷酷石板灰黑背毛 + 雪白三把火面罩/胸腹 + 冰蓝大眼 + 宝蓝项圈
            PetCoat::HuskyDog => CoatPalette {
                primary: Rgb::new(66, 74, 88),
                secondary: Rgb::new(246, 249, 252),
                ear_outer: Rgb::new(54, 62, 74),
                ear_inner: Rgb::new(238, 200, 200),
                stripe: None,
                forehead_m: None,
                eye_iris: Rgb::new(86, 198, 248),
                eye_pupil: Rgb::new(20, 26, 36),
                nose: Rgb::new(30, 32, 38),
                collar: Some(Rgb::new(52, 128, 230)),
                has_eyebrows: true,
                has_light_muzzle: true,
                has_light_paws: true,
                has_light_tail_tip: true,
                husky_mask: true,
                corgi_blaze: false,
                laowu_markings: false,
                outline_rim: None,
            },
            // 柯基：暖金焦糖背毛 + 蓬松雪白大围脖/额中线白道/小白袜 + 蜜桃小短尾 + 珊瑚红项圈
            PetCoat::CorgiDog => CoatPalette {
                primary: Rgb::new(226, 146, 62),
                secondary: Rgb::new(252, 245, 232),
                ear_outer: Rgb::new(212, 130, 48),
                ear_inner: Rgb::new(246, 186, 174),
                stripe: None,
                forehead_m: None,
                eye_iris: Rgb::new(42, 28, 22),
                eye_pupil: Rgb::new(18, 14, 12),
                nose: Rgb::new(36, 26, 22),
                collar: Some(Rgb::new(226, 82, 74)),
                has_eyebrows: true,
                has_light_muzzle: true,
                has_light_paws: true,
                has_light_tail_tip: true,
                husky_mask: false,
                corgi_blaze: true,
                laowu_markings: false,
                outline_rim: None,
            },
            // 彩蛋：老吴猫（雪白奶牛猫 + 经典中分黑刘海 + 外撇黑飞机耳 + 背/臀炭黑奶牛斑 + 淡定半眯傲娇眼）
            PetCoat::LaoWuCat => CoatPalette {
                primary: Rgb::new(245, 246, 248),
                secondary: Rgb::new(252, 252, 254),
                ear_outer: Rgb::new(24, 24, 28),
                ear_inner: Rgb::new(218, 186, 184),
                stripe: Some(Rgb::new(24, 24, 28)),
                forehead_m: None,
                eye_iris: Rgb::new(148, 172, 156),
                eye_pupil: Rgb::new(20, 22, 24),
                nose: Rgb::new(236, 148, 156),
                collar: None,
                has_eyebrows: false,
                has_light_muzzle: false,
                has_light_paws: false,
                has_light_tail_tip: false,
                husky_mask: false,
                corgi_blaze: false,
                laowu_markings: true,
                outline_rim: Some(Rgb::new(172, 178, 190)),
            },
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct RigProportions {
    pub body_len: f32,
    pub body_height: f32,
    pub chest_r: f32,
    pub waist_r: f32,
    pub hip_r: f32,
    pub head_r: f32,
    pub snout_len: f32,
    pub snout_r: f32,
    pub leg_r_top: f32,
    pub leg_r_paw: f32,
    pub stance_y: f32,
    pub tail_seg_len: f32,
    pub tail_r_base: f32,
    pub tail_r_tip: f32,
    pub floppy_ears: bool,
    pub ear_len: f32,
    pub ear_width: f32,
    pub ear_spread: f32,
    pub short_nub_tail: bool,
}

impl PetCoat {
    pub fn proportions(self) -> RigProportions {
        match self {
            // 橘猫：稍微更圆润一点的大橘体态
            PetCoat::OrangeCat => RigProportions {
                body_len: 0.56,
                body_height: 0.39,
                chest_r: 0.275,
                waist_r: 0.26,
                hip_r: 0.285,
                head_r: 0.36,
                snout_len: 0.06,
                snout_r: 0.145,
                leg_r_top: 0.125,
                leg_r_paw: 0.105,
                stance_y: 0.17,
                tail_seg_len: 0.17,
                tail_r_base: 0.092,
                tail_r_tip: 0.074,
                floppy_ears: false,
                ear_len: 0.21,
                ear_width: 0.16,
                ear_spread: 0.68,
                short_nub_tail: false,
            },
            // 狸花猫：精神干练一点的中华田园猫比例
            PetCoat::TabbyCat => RigProportions {
                body_len: 0.58,
                body_height: 0.41,
                chest_r: 0.255,
                waist_r: 0.235,
                hip_r: 0.265,
                head_r: 0.345,
                snout_len: 0.065,
                snout_r: 0.14,
                leg_r_top: 0.12,
                leg_r_paw: 0.10,
                stance_y: 0.165,
                tail_seg_len: 0.18,
                tail_r_base: 0.086,
                tail_r_tip: 0.070,
                floppy_ears: false,
                ear_len: 0.23,
                ear_width: 0.16,
                ear_spread: 0.66,
                short_nub_tail: false,
            },
            // 哈士奇：修长帅气狼犬轮廓 + 尖立狼耳 + 蓬松上卷狼尾
            PetCoat::HuskyDog => RigProportions {
                body_len: 0.65,
                body_height: 0.45,
                chest_r: 0.275,
                waist_r: 0.24,
                hip_r: 0.265,
                head_r: 0.34,
                snout_len: 0.25,
                snout_r: 0.162,
                leg_r_top: 0.125,
                leg_r_paw: 0.105,
                stance_y: 0.175,
                tail_seg_len: 0.145,
                tail_r_base: 0.118,
                tail_r_tip: 0.092,
                floppy_ears: false,
                ear_len: 0.26,
                ear_width: 0.155,
                ear_spread: 0.64,
                short_nub_tail: false,
            },
            // 柯基：长身 + 低底盘超萌小短腿 + 超大宽招风耳 + 蜜桃小绒球短尾！
            PetCoat::CorgiDog => RigProportions {
                body_len: 0.72,
                body_height: 0.30,
                chest_r: 0.285,
                waist_r: 0.265,
                hip_r: 0.29,
                head_r: 0.35,
                snout_len: 0.21,
                snout_r: 0.158,
                leg_r_top: 0.118,
                leg_r_paw: 0.098,
                stance_y: 0.18,
                tail_seg_len: 0.042,
                tail_r_base: 0.115,
                tail_r_tip: 0.10,
                floppy_ears: false,
                ear_len: 0.29,
                ear_width: 0.195,
                ear_spread: 0.84,
                short_nub_tail: true,
            },
            // 老吴猫：修长优雅奶牛猫身材 + 标志性外撇大飞机耳！
            PetCoat::LaoWuCat => RigProportions {
                body_len: 0.62,
                body_height: 0.43,
                chest_r: 0.245,
                waist_r: 0.225,
                hip_r: 0.255,
                head_r: 0.335,
                snout_len: 0.085,
                snout_r: 0.135,
                leg_r_top: 0.112,
                leg_r_paw: 0.095,
                stance_y: 0.16,
                tail_seg_len: 0.185,
                tail_r_base: 0.082,
                tail_r_tip: 0.066,
                floppy_ears: false,
                ear_len: 0.25,
                ear_width: 0.155,
                ear_spread: 1.08,
                short_nub_tail: false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EyeStyle {
    Normal,
    Happy,   // ^ ^
    Closed,  // - -
    Wide,    // O O (dizzy/surprised)
    Squint,  // > < or relaxed
    Dilated, // Cat hunting: huge expanded black pupils locked onto target!
    Focused, // Dog hunting: intensely concentrated forward gaze
}

#[derive(Debug, Clone, Copy)]
pub struct LegPose {
    pub root: Vec3,
    pub mid: Vec3,
    pub paw: Vec3,
}

#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub hips: Vec3,
    pub waist: Vec3,
    pub chest: Vec3,
    pub neck: Vec3,
    pub head: Vec3,
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub head_roll: f32,
    pub ear_twitch: f32,
    pub ear_droop: f32,
    /// 4 legs: 0=FL, 1=FR, 2=BL, 3=BR
    pub legs: [LegPose; 4],
    /// 6-point tail spline starting from tail root at hips
    pub tail: [Vec3; 6],
    /// Whole body extra transforms (used for spin/fall/roll)
    pub body_roll: f32,
    pub body_pitch: f32,
    pub body_yaw_offset: f32,
    pub roll_ball_amount: f32,
    pub roll_spin_angle: f32,
    /// Facial expression & props
    pub eyes: EyeStyle,
    pub mouth_open: f32,
    pub tongue_out: f32,
    pub show_zzz: f32,
    pub show_hearts: f32,
    pub show_stars: f32,
    pub show_speech: f32,
    pub show_loading: f32,
    pub paw_impact: Option<(Vec3, f32)>,
    pub typing_spark: Option<(Vec3, f32, bool)>,
    pub purr_lines: f32,
    pub show_yarn: bool,
    pub yarn_pos: Vec3,
}
