use crate::offered::{FilePin, ModelKind, Provided};

pub const PROVIDED: &[Provided] = &[
    Provided {
        name: "voyage-4-nano",
        kind: ModelKind::Embedding,
        hash: "cc962a5968be00f5c7e34b56fbe59469850e1ed06fd15a2adc92107b961309ec",
        repository: "tobiaswuerth/sift-voyage-4-nano",
        revision: "5fd35b841d06ae98372bb1a0a00f3701b5b38361",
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
                hash: "d467e88bb42291a53b1caa21b3db6b05202409dbd4e79bb01d0dd1aece659ef9",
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
        kind: ModelKind::Ranking,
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
    Provided {
        name: "paddleocr-vl-1.8",
        kind: ModelKind::Reading,
        hash: "5d3af948e157eabb06377e8df063a0ed935c3996d314b441ed272d9ba922b1dd",
        repository: "tobiaswuerth/sift-paddleocr-vl-1.8",
        revision: "12969474901ebbb9d754f3b187c3210808a51a9d",
        licence: "Apache-2.0",
        files: &[
            FilePin {
                name: "package.json",
                length: 861,
                hash: "cce9e23787ec9af77f68af1240cd4278926b70da2a83713b9c70e4b804cec167",
            },
            FilePin {
                name: "tokenizer.json",
                length: 11_189_060,
                hash: "664e6c2425fd92e710a67a919753493657005ddcd1cb839737b6678db3edf3c3",
            },
            FilePin {
                name: "reference.json",
                length: 202,
                hash: "d76d7412ffa4ec612eb587cc6e7a97fe576e3c140438e53c445ba54679533804",
            },
            FilePin {
                name: "graphs.gpu/decoder.onnx",
                length: 196_194,
                hash: "6a0b1a1876b0d25229b38a020881a62f423763f9a8af07254199a0520eb3828e",
            },
            FilePin {
                name: "graphs.gpu/fold.onnx",
                length: 11_252,
                hash: "55b26eccbe868dfe688bf7e8a8f64f4b21d0ffe5ea92080f505ee7b968305daf",
            },
            FilePin {
                name: "graphs.gpu/seat.onnx",
                length: 9342,
                hash: "18872c6442215c45d58510e57e0e8d0acfff77ec91be9edda1a3dfeb743722fe",
            },
            FilePin {
                name: "graphs.gpu/blank.onnx",
                length: 15_225,
                hash: "2b9ce2363e1b70a223780d22b0a2995a85e9c447de773e2198768f7d72d770b8",
            },
            FilePin {
                name: "graphs.gpu/stack.onnx",
                length: 8271,
                hash: "1db8d9028f6a2be90606c13cdc38174d0f4797588cf5dc6a8f3c476c54681270",
            },
            FilePin {
                name: "graphs.gpu/weights.safetensors",
                length: 933_326_952,
                hash: "0dc7a4c113d15dc1182eb1ecf57c47acaedab06ec75537d3fbe9120e261263b7",
            },
            FilePin {
                name: "graphs.gpu/sight/sight.onnx",
                length: 287_889,
                hash: "31890bac772848975bdfcaeb56c65b854e86b5a56acea1a494f36e98cd0fcfb4",
            },
            FilePin {
                name: "graphs.gpu/sight/weights.safetensors",
                length: 877_951_816,
                hash: "bb0671bb903ded902195cce15ad0304f6828b321227e20fac4d6d5761588aeff",
            },
            FilePin {
                name: "graphs.cpu/decoder.onnx",
                length: 188_745,
                hash: "523e8ba83ed9c5b76227273120d0ad83a48635061775a21bf1842d540024b4d3",
            },
            FilePin {
                name: "graphs.cpu/fold.onnx",
                length: 11_254,
                hash: "dd0789cdf18483a8dd718fa6f17f7511606115182f346164b146f309d3769484",
            },
            FilePin {
                name: "graphs.cpu/seat.onnx",
                length: 9344,
                hash: "c16786946e1dd5873019371984a27611c06a5b6579f9f9c4e6c84adc09a4fd8c",
            },
            FilePin {
                name: "graphs.cpu/blank.onnx",
                length: 15_227,
                hash: "4b2973f0324e423a60b1592d7c5531af44e00708cbde0fc611ceb3da053b0492",
            },
            FilePin {
                name: "graphs.cpu/stack.onnx",
                length: 8271,
                hash: "bee21eb56d7d348a9531b658a674ed5c09d39c90cb3dda9e8c99d0955797d65f",
            },
            FilePin {
                name: "graphs.cpu/weights.safetensors",
                length: 1_866_635_645,
                hash: "bc80319a6e538deb05295768370eb5e8461591f5d093e1973f7569a08a995d5a",
            },
            FilePin {
                name: "graphs.cpu/sight/sight.onnx",
                length: 270_688,
                hash: "11d9303b77c29f216d306fad18cb34c3913d7903bd988cbe39b911454ebf63c7",
            },
            FilePin {
                name: "graphs.cpu/sight/weights.safetensors",
                length: 1_755_847_161,
                hash: "ef6d1cf26aacbdec17d8fb0290193282fbcbd1dce57960bebb66f82e11ec755c",
            },
        ],
    },
    Provided {
        name: "pp-doclayoutv4",
        kind: ModelKind::Layout,
        hash: "8c44206b517ab5e16cd768f534a45e21ca58c7eed4e95cd5d10f381ee068dd09",
        repository: "tobiaswuerth/sift-pp-doclayoutv4",
        revision: "d34346b0884fc078531c1c5ea47276d67681da49",
        licence: "Apache-2.0",
        files: &[
            FilePin {
                name: "package.json",
                length: 575,
                hash: "cfd8bf3e51d403f87d14ecac2b70c8fb6f55ab2a7e6b39d008cf17933f6fc79c",
            },
            FilePin {
                name: "reference.json",
                length: 367,
                hash: "da6e17b07128ad869646fc89761f02503751370336a533573ee7434431936004",
            },
            FilePin {
                name: "graphs.gpu/layout.onnx",
                length: 1_096_335,
                hash: "472b1421d26eb949b26fc329ddb4458f7219050fa2da463ec397d8e7ed73481f",
            },
            FilePin {
                name: "graphs.gpu/weights.safetensors",
                length: 67_515_827,
                hash: "4835f01e21ff5a4848dd07162fd8dd93fcee8c95a5b8d8914fc21430a6ffc864",
            },
            FilePin {
                name: "graphs.cpu/layout.onnx",
                length: 1_891_126,
                hash: "f8eac6a052481e6a981f8acec4f1ed504b391beaba9b7d8d4f69c5f942cea06b",
            },
            FilePin {
                name: "graphs.cpu/weights.safetensors",
                length: 134_919_284,
                hash: "c60edd658f6fd44d4996b302247bd7bc615979d12b3f6058b59ea412ee75b994",
            },
        ],
    },
    Provided {
        name: "pleias-ocr",
        kind: ModelKind::Lines,
        hash: "4c702c3e719f60e2308c6ac35e5cb47bf16b88e0caef97d60b2a62adb9a064ff",
        repository: "tobiaswuerth/sift-pleias-ocr",
        revision: "5562887662abf6e099d2e5315c582bd9a9d694b6",
        licence: "MIT",
        files: &[
            FilePin {
                name: "package.json",
                length: 164,
                hash: "3ccff86b2484c007b11c10d01e95173a9c75a4cc654496e07fcd361a7055ef13",
            },
            FilePin {
                name: "letters.json",
                length: 14_929,
                hash: "42cb6c911f11fbd7e68bba2817548deffa5b7a8c29915f2f62e75c4e4b0a509a",
            },
            FilePin {
                name: "reference.json",
                length: 21,
                hash: "f561e755aa3db7894812d2b9e3efad1a3f68d22f3c4e7cd8c5d4641ef3229581",
            },
            FilePin {
                name: "detector.onnx",
                length: 945_534,
                hash: "d70c7fbcce4dc9577aa8e7a4830471b4f8241dba0daeca3fb09b1811eab21c8c",
            },
            FilePin {
                name: "recogniser.onnx",
                length: 11_206_211,
                hash: "1e865928948ff15a47a2ad5de1ba0ded6bcbf07e6da64739712483e768ed2f11",
            },
        ],
    },
    Provided {
        name: "lightonocr-3-1b",
        kind: ModelKind::Describing,
        hash: "7bcbd289266342d51853379821d45c83104b3c40806520f07781a0be98417778",
        repository: "tobiaswuerth/sift-lightonocr-3-1b",
        revision: "ce43ef5591919df348ec42e040b1e8567ccfd968",
        licence: "Apache-2.0",
        files: &[
            FilePin {
                name: "package.json",
                length: 825,
                hash: "c2c7dd555b9723648cf2dbc4725699f09dd7b6d2c7d7a5e9e945a2d65ddab78c",
            },
            FilePin {
                name: "tokenizer.json",
                length: 11_422_822,
                hash: "ccf3d677ef9a05f4ec1541146ac01a2691b561f2cbcbcc93405ed7f8ad70d0a7",
            },
            FilePin {
                name: "reference.json",
                length: 633,
                hash: "4cbadd821d5c48c252fe21c74d45759d391973c184d1597b7b49664e23bfa71b",
            },
            FilePin {
                name: "graphs.gpu/decoder.onnx",
                length: 349_695,
                hash: "68ec9f750a90829325109938563f994c8b76a371b33e2be623a028f70e4cebc3",
            },
            FilePin {
                name: "graphs.gpu/fold.onnx",
                length: 17_206,
                hash: "24ef8f76f590257b1e45888ba1b4e017d7137538f410853d2fb60f6aca7df4ba",
            },
            FilePin {
                name: "graphs.gpu/seat.onnx",
                length: 14_242,
                hash: "2398f4c1c0df1600b9ba56b62aad3a6b754d8f4fc49827c9a0c59a1e3c9683e9",
            },
            FilePin {
                name: "graphs.gpu/blank.onnx",
                length: 23_826,
                hash: "77d7e33a8762ea59a5e25c4513695dbe5ea860ee2dd7d12dc7ceb875bead4f67",
            },
            FilePin {
                name: "graphs.gpu/stack.onnx",
                length: 12_951,
                hash: "01f254ae89d99d556db9211b7c5a09621650a15079abc558f511ff4b444f283a",
            },
            FilePin {
                name: "graphs.gpu/weights.safetensors",
                length: 1_192_139_401,
                hash: "f1db88cd181577cd32d3ecfeb7e65c4bccf21e28e41baba176ad9ca3a82a3e0d",
            },
            FilePin {
                name: "graphs.gpu/sight/sight.onnx",
                length: 203_808,
                hash: "5d1eddb83316792d14f31f17db0dae981da7b1d32e60a8c6376dc99e7ed8cf2e",
            },
            FilePin {
                name: "graphs.gpu/sight/weights.safetensors",
                length: 819_227_008,
                hash: "f8358390b94ed4b00e9afeaa822fa53a67a4c76dc451fb7514ac6c9c8c4c711d",
            },
            FilePin {
                name: "graphs.cpu/decoder.onnx",
                length: 329_705,
                hash: "6a1e92fbad0ea6d2c25f7bdefbe523ddf5f0643a07707dbcea8988fc21b6cc37",
            },
            FilePin {
                name: "graphs.cpu/fold.onnx",
                length: 17_208,
                hash: "b35d2c6f2cc5bc5917ad89e5535ca0257ff05ef160660ff5f11115dbd6fd72c2",
            },
            FilePin {
                name: "graphs.cpu/seat.onnx",
                length: 14_244,
                hash: "4f8ad169c78889cff4d1615ac5fa432f18e3f6c838962d3393fdd234b0af3848",
            },
            FilePin {
                name: "graphs.cpu/blank.onnx",
                length: 23_828,
                hash: "9333c9b8780020bd961560502817e5b4f3c550c9f3032cbe39d864b47400c11d",
            },
            FilePin {
                name: "graphs.cpu/stack.onnx",
                length: 12_951,
                hash: "dbdd469d10f36f3a904b2f0b51829f9d6682c2744386c83f4fe7031263dab110",
            },
            FilePin {
                name: "graphs.cpu/weights.safetensors",
                length: 2_384_239_587,
                hash: "a8ad5c9c25dd6515d39f9eb268c3e097966afcf014c905d35754d82c60ce560d",
            },
            FilePin {
                name: "graphs.cpu/sight/sight.onnx",
                length: 193_726,
                hash: "5839f6ae7eaebe3706d75e883acb84f8cf02a6a1727d0bb69c65571949614008",
            },
            FilePin {
                name: "graphs.cpu/sight/weights.safetensors",
                length: 1_638_423_115,
                hash: "79963b5ebf52231aa7ec3f2a00bb2ddddb45ffce87c300b1cc0ddc6cae371c90",
            },
        ],
    },
];
