use candle_core::{D, Device, Result, Tensor};
use candle_nn::ops::{layer_norm, rms_norm, softmax_last_dim};

// Two masks are added and a padded row may be shut entirely: a finite value keeps the sum finite, and the weights of
// a wholly shut row even instead of undefined.
const SHUT: f32 = -1.0e30;

// A bias added to a wide result costs about as much as the multiply that made it. As a row of the weight, under a
// block of ones in the input, it costs a quarter of that; the block is sixteen wide as the multiply slows on odd widths.
const BLOCK: usize = 16;

fn rows(input: &Tensor, weight: &Tensor, each: impl FnOnce(Tensor) -> Result<Tensor>) -> Result<Tensor> {
    let mut dims = input.dims().to_vec();
    let inner = dims.pop().unwrap_or(1);
    let flat = each(input.reshape(((), inner))?)?;
    dims.push(weight.dim(1)?);
    flat.reshape(dims)
}

pub(crate) fn linear(input: &Tensor, weight: &Tensor) -> Result<Tensor> {
    rows(input, weight, |flat| flat.matmul(weight))
}

pub(crate) fn affine(input: &Tensor, weight: &Tensor, bias: &Tensor) -> Result<Tensor> {
    rows(input, weight, |flat| flat.matmul(weight)?.broadcast_add(bias))
}

pub(crate) fn folded(weight: &Tensor, bias: &Tensor) -> Result<Tensor> {
    let rest = Tensor::zeros((BLOCK - 1, bias.dim(0)?), bias.dtype(), bias.device())?;
    Tensor::cat(&[weight, &bias.unsqueeze(0)?, &rest], 0)
}

pub(crate) fn carried(input: &Tensor, weight: &Tensor) -> Result<Tensor> {
    rows(input, weight, |flat| {
        let ones = Tensor::ones((flat.dim(0)?, BLOCK), flat.dtype(), flat.device())?;
        Tensor::cat(&[&flat, &ones], 1)?.matmul(weight)
    })
}

pub(crate) fn scaled(input: &Tensor, weight: &Tensor, eps: f32) -> Result<Tensor> {
    rms_norm(&input.contiguous()?, weight, eps)
}

pub(crate) fn centred(input: &Tensor, (weight, bias): (&Tensor, &Tensor), eps: f32) -> Result<Tensor> {
    layer_norm(&input.contiguous()?, weight, bias, eps)
}

pub(crate) struct Turns {
    cos: Tensor,
    sin: Tensor,
}

impl Turns {
    pub(crate) fn new(length: usize, width: usize, theta: f64, like: &Tensor) -> Result<Self> {
        let half = (width / 2).max(1);
        let mut cos = Vec::with_capacity(length * width);
        let mut sin = Vec::with_capacity(length * width);
        for place in 0..length {
            for turn in (0..half).chain(0..half) {
                let angle = f64::from(u32::try_from(place).unwrap_or(u32::MAX))
                    / theta.powf(
                        f64::from(u32::try_from(2 * turn).unwrap_or(u32::MAX))
                            / f64::from(u32::try_from(2 * half).unwrap_or(1)),
                    );
                cos.push(angle.cos());
                sin.push(if sin.len() % (2 * half) < half { -angle.sin() } else { angle.sin() });
            }
        }
        let shaped =
            |values: Vec<f64>| Tensor::from_vec(values, (length, 2 * half), like.device())?.to_dtype(like.dtype());
        Ok(Self { cos: shaped(cos)?, sin: shaped(sin)? })
    }

    pub(crate) fn turned(&self, input: &Tensor) -> Result<Tensor> {
        let (length, half) = (input.dim(D::Minus2)?, input.dim(D::Minus1)? / 2);
        let (cos, sin) = (self.cos.narrow(0, 0, length)?, self.sin.narrow(0, 0, length)?);
        let (first, second) = (input.narrow(D::Minus1, 0, half)?, input.narrow(D::Minus1, half, half)?);
        let swapped = Tensor::cat(&[&second, &first], D::Minus1)?;
        input.broadcast_mul(&cos)? + swapped.broadcast_mul(&sin)?
    }
}

pub(crate) fn veil(length: usize, open: impl Fn(usize, usize) -> bool, like: &Tensor) -> Result<Tensor> {
    let mut values = Vec::with_capacity(length * length);
    for from in 0..length {
        for to in 0..length {
            values.push(if open(from, to) { 0.0 } else { SHUT });
        }
    }
    Tensor::from_vec(values, (length, length), like.device())?.to_dtype(like.dtype())
}

pub(crate) fn padded(lengths: &[usize], longest: usize, like: &Tensor) -> Result<Tensor> {
    let mut values = Vec::with_capacity(lengths.len() * longest);
    for length in lengths {
        values.extend((0..longest).map(|place| if place < *length { 0.0 } else { SHUT }));
    }
    Tensor::from_vec(values, (lengths.len(), 1, 1, longest), like.device())?.to_dtype(like.dtype())
}

/// Padding as one more column of the queries (ones) and of the keys (nothing for a token, shut for padding): their
/// product then holds the mask, where adding it to every score would cost three times the product itself.
pub(crate) struct Shut {
    ones: Tensor,
    keys: Tensor,
}

impl Shut {
    pub(crate) fn new(lengths: &[usize], longest: usize, heads: usize, like: &Tensor) -> Result<Option<Self>> {
        if lengths.iter().all(|length| *length == longest) {
            return Ok(None);
        }
        let shape = (lengths.len(), heads, longest, 1);
        let keys = padded(lengths, longest, like)?.transpose(2, 3)?.broadcast_as(shape)?.contiguous()?;
        Ok(Some(Self { ones: Tensor::ones(shape, like.dtype(), like.device())?, keys }))
    }

    pub(crate) fn on(&self, query: &Tensor, key: &Tensor) -> Result<(Tensor, Tensor)> {
        Ok((Tensor::cat(&[query, &self.ones], 3)?, Tensor::cat(&[key, &self.keys], 3)?))
    }
}

pub(crate) fn attended(query: &Tensor, key: &Tensor, value: &Tensor, veil: Option<&Tensor>) -> Result<Tensor> {
    let width = value.dim(D::Minus1)?;
    let scale = 1.0 / f64::from(u32::try_from(width).unwrap_or(1)).sqrt();
    let mut weights = (query * scale)?.matmul(&key.transpose(D::Minus2, D::Minus1)?)?;
    if let Some(veil) = veil {
        weights = weights.broadcast_add(veil)?;
    }
    softmax_last_dim(&weights)?.matmul(value)
}

pub(crate) fn headed(input: &Tensor, heads: usize) -> Result<Tensor> {
    let (rows, length, width) = input.dims3()?;
    input.reshape((rows, length, heads, width / heads))?.transpose(1, 2)?.contiguous()
}

pub(crate) fn joined(input: &Tensor) -> Result<Tensor> {
    let (rows, heads, length, width) = input.dims4()?;
    input.transpose(1, 2)?.contiguous()?.reshape((rows, length, heads * width))
}

pub(crate) fn tokens(rows: &[Vec<u32>], pad: u32, device: &Device) -> Result<(Tensor, Vec<usize>)> {
    let lengths: Vec<usize> = rows.iter().map(|row| row.len().max(1)).collect();
    let longest = lengths.iter().copied().max().unwrap_or(1);
    let mut ids = Vec::with_capacity(rows.len() * longest);
    for row in rows {
        ids.extend(row.iter().copied().chain(std::iter::repeat(pad)).take(longest));
    }
    Ok((Tensor::from_vec(ids, (rows.len(), longest), device)?, lengths))
}

pub(crate) fn looked(table: &Tensor, ids: &Tensor) -> Result<Tensor> {
    let (rows, length) = ids.dims2()?;
    table.index_select(&ids.flatten_all()?, 0)?.reshape((rows, length, table.dim(1)?))
}
