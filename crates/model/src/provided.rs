use crate::formula::Purpose;
use crate::offered::{FilePin, Provided};

pub const PROVIDED: &[Provided] = &[
    Provided {
        name: "voyage-4-nano",
        kind: Purpose::Embedding,
        hash: "3d0d5b6e846b3c6dae43521b884d607b45f765650c31fcadbb648026080f7a8c",
        repository: "tobiaswuerth/sift-voyage-4-nano",
        revision: "62f17b76f00e317d2f7108725468cc0cde936e4b",
        licence: "Apache-2.0",
        files: &[
            FilePin {
                name: "package.json",
                length: 498,
                hash: "bc97e92711ec9e99e0ba9048cb10e40fb04df8cb32ba9e462ce3557890824c39",
            },
            FilePin {
                name: "tokenizer.json",
                length: 7_031_645,
                hash: "b91332ca0c7a5f8e173effc53337026f64f17d4f25ca09205d4c1d5ecae4d621",
            },
            FilePin {
                name: "reference.bin",
                length: 109_792,
                hash: "43f5cdfdfc203e728b44c5c90b157d6261868c80d396c9508cd3173c9ba0d623",
            },
            FilePin {
                name: "graphs.gpu/model.onnx",
                length: 4_323_277,
                hash: "c7df0fd0d6dbd274ff3acc978c74bff1e9e8445b82786844a7473fa2aa1c1845",
            },
            FilePin {
                name: "graphs.gpu/weights.safetensors",
                length: 692_918_971,
                hash: "ab8031fbf12e6b8268410592f622a6a9d984120569dab043e0d8f3ccda58c65a",
            },
            FilePin {
                name: "graphs.cpu/model.onnx",
                length: 8_510_164,
                hash: "8a9e01868b190e3526df032e584ca7a1c90bc17650d8bc6534727856e1df2fc9",
            },
            FilePin {
                name: "graphs.cpu/weights.safetensors",
                length: 1_385_823_044,
                hash: "76dafd12953a76b99f2d40572eab1cf3316ef988738cb1ae1a03969d3d58d0bb",
            },
        ],
    },
    Provided {
        name: "multilingual-reranker-base",
        kind: Purpose::Ranking,
        hash: "f4e5dfe1c2c4a1b833f71053c5f888129346c23adcf70ad7ab2f90d17f4bcbd0",
        repository: "tobiaswuerth/sift-multilingual-reranker-base",
        revision: "dd30f02bb96746b57e2e72f5a8b3739fb0aa0f65",
        licence: "Apache-2.0",
        files: &[
            FilePin {
                name: "package.json",
                length: 396,
                hash: "053a31270625f9aecf10c2c196d1261b0792baeaef672c2edd103a77202edcf6",
            },
            FilePin {
                name: "tokenizer.json",
                length: 34_363_439,
                hash: "f87f0c90c545af6a03b82eabf38fa598a375fc99e9dbc73784814b964d954237",
            },
            FilePin {
                name: "reference.bin",
                length: 4412,
                hash: "c806ac89895f3c4734f8b81f3a35e6c6a35b96868bf917839af9aef1ec6fd414",
            },
            FilePin {
                name: "graphs.gpu/model.onnx",
                length: 487_330,
                hash: "d77221b3d2f5fa4085dd1944ec45d44e766f80d16a3a5da9a209df7ddb92a353",
            },
            FilePin {
                name: "graphs.gpu/weights.safetensors",
                length: 615_076_159,
                hash: "fa27481d5666b23c1307335ea857c97b8cf4813d1ae542b0209372aa5b808fef",
            },
            FilePin {
                name: "graphs.cpu/model.onnx",
                length: 739_148,
                hash: "c19d8db338f78a61fe7f0c7f18257d0ca3b88005cf2916e54442cc4b4159a1db",
            },
            FilePin {
                name: "graphs.cpu/weights.safetensors",
                length: 1_230_138_314,
                hash: "2f9f030bf276c04c58f539713950b618856b16d572d59f7c0694d097d20f5f95",
            },
        ],
    },
];
