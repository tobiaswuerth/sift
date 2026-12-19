use sift_store::failure::Failure;

pub(crate) struct Timely<T> {
    pub(crate) value: T,
    pub(crate) whole: bool,
}

pub(crate) fn timely<T: Default>(read: Result<T, Failure>) -> Result<Timely<T>, Failure> {
    match read {
        Ok(value) => Ok(Timely { value, whole: true }),
        Err(Failure::Late(_)) => Ok(Timely { value: T::default(), whole: false }),
        Err(failure) => Err(failure),
    }
}
