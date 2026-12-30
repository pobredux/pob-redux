use redux_mods::{LeechSteps, LEECHED};

pub(crate) mod poe1;
pub(crate) mod poe2;

const COUNT: usize = LEECHED.len();
pub(crate) const LIFE: usize = 0;
pub(crate) const MANA: usize = 1;
pub(crate) const SHIELD: usize = 2;

pub(crate) type Numbers = Vec<(&'static str, f64)>;
/// One number for each resource, in the order of `LEECHED`.
pub(crate) type Each = [f64; COUNT];

#[derive(Clone, Debug)]
pub(crate) enum Leech {
    Poe1(Box<poe1::Leech>),
    Poe2(Box<poe2::Leech>),
}

/// What the hits work with: the settled pools and how fast they recover.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pools {
    pub size: Each,
    pub recovery: Each,
}

/// The weapons a skill hits with.
#[derive(Clone, Copy)]
pub(crate) struct Hands<'a> {
    pub main: &'a LeechSteps,
    pub off: Option<&'a LeechSteps>,
    /// One use hits with both weapons.
    pub both_hit: bool,
}

impl Leech {
    pub fn numbers(&self) -> Numbers {
        match self {
            Self::Poe1(leech) => leech.numbers(),
            Self::Poe2(leech) => leech.numbers(),
        }
    }

    /// The numbers of the main hand, then of the off hand.
    pub fn of_hands(&self) -> [Numbers; 2] {
        match self {
            Self::Poe1(_) => [Vec::new(), Vec::new()],
            Self::Poe2(leech) => [leech.main.numbers(), leech.off.as_ref().map(poe2::Hand::numbers).unwrap_or_default()],
        }
    }
}

macro_rules! of_each {
    ($after:literal) => {
        [concat!("Life", $after), concat!("Mana", $after), concat!("EnergyShield", $after)]
    };
    ($before:literal, $after:literal) => {
        [concat!($before, "Life", $after), concat!($before, "Mana", $after), concat!($before, "EnergyShield", $after)]
    };
}
pub(crate) use of_each;

pub(crate) fn give(to: &mut Numbers, names: [&'static str; COUNT], values: Each) {
    to.extend(names.into_iter().zip(values));
}

pub(crate) fn each(value: impl FnMut(usize) -> f64) -> Each {
    std::array::from_fn(value)
}
