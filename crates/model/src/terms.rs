#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LicenceTerms {
    pub name: &'static str,
    pub publisher: &'static str,
    pub page: &'static str,
    pub text: Option<&'static str>,
    pub remark: Option<&'static str>,
}

const NVIDIA: &str = "NVIDIA";

pub(crate) const RUNTIME_TERMS: LicenceTerms = LicenceTerms {
    name: "MIT",
    publisher: "Microsoft",
    page: "https://github.com/microsoft/onnxruntime/blob/v1.32.0/LICENSE",
    text: Some("licences/onnxruntime.txt"),
    remark: None,
};

pub(crate) const CUDART_TERMS: LicenceTerms = LicenceTerms {
    name: "NVIDIA-CUDA",
    publisher: NVIDIA,
    page: "https://docs.nvidia.com/cuda/eula/index.html",
    text: Some("licences/cudart.txt"),
    remark: None,
};

pub(crate) const CUBLAS_TERMS: LicenceTerms =
    LicenceTerms { name: "NVIDIA-cuBLAS", text: Some("licences/cublas.txt"), ..CUDART_TERMS };

pub(crate) const CUDNN_TERMS: LicenceTerms = LicenceTerms {
    name: "NVIDIA-cuDNN",
    publisher: NVIDIA,
    page: "https://docs.nvidia.com/deeplearning/cudnn/latest/reference/eula.html",
    text: Some("licences/cudnn.txt"),
    remark: None,
};

pub(crate) const TENSORRT_TERMS: LicenceTerms = LicenceTerms {
    name: "NVIDIA-TensorRT",
    publisher: NVIDIA,
    page: "https://docs.nvidia.com/deeplearning/tensorrt/latest/reference/sla.html",
    text: Some("licences/tensorrt.txt"),
    remark: Some(
        "It lets the software collect technical information about this machine that does not identify a person. The \
         text that binds is the one in the package, and the text on the page differs from it today",
    ),
};

pub(crate) const RTX_TERMS: LicenceTerms = LicenceTerms {
    name: "NVIDIA-TensorRT-RTX",
    publisher: NVIDIA,
    page: "https://docs.nvidia.com/deeplearning/tensorrt-rtx/latest/reference/sla.html",
    text: None,
    remark: Some(
        "The package holds no licence text, so the page is the text. It also brings NVIDIA's CUDA runtime, whose \
         licence is at https://docs.nvidia.com/cuda/eula/index.html",
    ),
};
