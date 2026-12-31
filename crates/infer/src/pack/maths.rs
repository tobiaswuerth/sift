pub(crate) fn square_root(value: f32) -> f32 {
    libm::sqrtf(value)
}

pub(crate) fn logarithm(value: f64) -> f64 {
    libm::log(value)
}

pub(crate) fn power(base: f64, exponent: f64) -> f64 {
    libm::pow(base, exponent)
}

pub(crate) fn sine(angle: f64) -> f64 {
    libm::sin(angle)
}

pub(crate) fn cosine(angle: f64) -> f64 {
    libm::cos(angle)
}
