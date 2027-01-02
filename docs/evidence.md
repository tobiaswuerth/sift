# Evidence

What was measured for sift 4 on 2026-12-17 and 2026-12-18. The other files cite a section here as [M n]. The numbers
come from throwaway harnesses on public data; raw results, vectors and scripts stay outside the repository.

## 1. Method and limits

- **Machine:** 32 threads, 192 GB RAM, one 24 GB GPU (RTX 4090), NVMe, Windows 11. Speeds were taken with the GPU
  otherwise idle.
- **Quality:** nDCG@10 over 12 public sets with 3,833 queries: science (4 sets, among them SciFact, NFCorpus,
  LitSearch), finance (FiQA), German (3, among them GermanQuAD, MIRACL-de), law (LegalQuAD, GerDaLIR) and long
  documents (MLDR-de, MLDR-en). The long sets were subsampled; no set holds more than 25,000 passages.
- **Fidelity:** texts were cut by the engine's cutter and words scored by the engine's rules (equal to the engine to
  four digits on two sets); "fused" applies the engine's fusion (5). The engine's vectors equal PyTorch's (cosine
  .99996).
- **Limits:** small corpora, so nothing here speaks for vector search at 10^7 passages or more. One machine. Model
  speeds are forward passes unless stated. Differences below about .005 are noise (paired bootstrap of the two
  leading models: -.004 [-.010, +.001]).

## 2. Models

Passages of 200 words; names are the harness's short names. Fused with words, and meaning alone:

| Model | Fused | Meaning | | Model | Fused | Meaning |
|---|---|---|---|---|---|---|
| pplx-embed 0.6b (28 layers) | .767 | .755 | | gte-multilingual-base | .742 | .696 |
| **voyage-4-nano**, 2,048 dims | .765 | .746 | | bge-m3 | .741 | .709 |
| **voyage-4-nano**, 1,024 dims | **.763** | .741 | | harrier 270m | .737 | .701 |
| harrier 0.6b | .757 | .736 | | bekko a25m | .736 | .706 |
| arctic-embed-l v2 | .753 | .733 | | granite r2 311m | .734 | .687 |
| qwen3-embedding 0.6b | .750 | .718 | | multilingual-e5-small | .722 | .673 |
| EmbeddingGemma 2 (sift 3's default) | .745 | .706 | | granite 97m | .717 | .657 |
| multilingual-e5-large-instruct | .742 | .705 | | words alone | .639 | |

- Voyage at 1,024 dims by group: science .674, finance .569, German .823, law .822, long documents .889.
- The fast small model loses where it matters to the owner: bekko a25m finance .479, law .777; EmbeddingGemma 2
  finance .443.
- **Decided (owner, 2026-12-18): voyage-4-nano at 1,024 dimensions.** Within noise of the best, 2.2 times its speed
  (6), Apache-2.0. It is a Qwen3 that reads both ways: 12 layers, hidden size 1,024, a projection to 2,048, trained to
  be cut to 1,024, 512 or 256 ([model card](https://huggingface.co/voyageai/voyage-4-nano)).
- Not screened: models under non-commercial or gated licences, and models that need unreviewed custom code.
- **Screened again, 2026-12-23:** six newer models beside the two leaders, on the same sets with the same fusion
  (meaning alone in brackets). Nemotron-3-Embed-1B .778 at 2,048 dims and .772 at 1,024 (.773, .764); pplx-embed
  0.6b .767 (.755); voyage-4-nano .765 and .763 (.746, .742); deepset-mxbai-embed-de-large .745 (.716);
  F2LLM-v2-0.6B .731 (.654); ML-Embed-0.6B .725 (.657); bekko a8m .722 (.689); F2LLM-v2 at 160 M .700 and at 80 M
  .688. On the three German sets: Nemotron .843 at 1,024 dims, pplx .840, voyage .823. In the PyTorch harness
  Nemotron (1.14 billion parameters, OpenMDW-1.1) embeds about a quarter of voyage's tokens a second and holds nine
  times its GPU memory. pplx-embed-v2 needs a loop the graph route lacks and was left out.
- **Decided again (owner, 2026-12-24): voyage-4-nano stays.** The best newer model leads by .009 at equal
  dimensions.

## 3. Dimensions and codes

The engine stores one sign bit and one 8-bit code per dimension: 9 bits. Fused nDCG@10 by dimensions kept:

| Dims | voyage-4-nano | pplx 0.6b | arctic-l | Bytes per passage |
|---|---|---|---|---|
| 1,024 | .763 | .767 | .753 | 1,152 |
| 512 | .756 | .763 | .750 | 576 |
| 256 | .746 | .751 | .748 | 288 |

- Candidates by sign bits (2,000), rescored by the 8-bit codes, ranked the same as exact vectors at every size, on
  these small sets.
- This agrees with 168 configurations on 38 tasks: 8-bit costs at most 1.5 points, one halving of dimensions is not
  detectable, one-bit codes alone are significantly worse [2611.06859]; one-bit search keeps about 96% only with
  rescoring ([Hugging Face](https://huggingface.co/blog/embedding-quantization)).

## 4. Passage size and variants

Six sets with long documents, voyage-4-nano at 1,024 dims. The text is the same for every cut (27.3 million tokens),
so encoding time does not change with passage size; storage and scan do.

| Words per passage (target) | 100 | 200 | 400 | 800 |
|---|---|---|---|---|
| Fused nDCG@10 | .804 | .806 | .802 | .794 |
| Meaning alone, long sets (2,048 dims) | .827 | .810 | .780 | .749 |
| Passages | 160k | 82k | 44k | 27k |
| Tokens per passage | 172 | 335 | 623 | 1,011 |
| Questions whose 4,000-character answer holds a relevant passage's text | 88% | 84% | 77% | 31% |
| The same for 8,000 characters | 91% | 88% | 85% | 76% |

- At equal storage, halving dimensions beats doubling passages: 200 words at 512 dims .799 (text in the answer 83%)
  against 400 words at 1,024 dims .802 (77%).
- Variants on the four long sets (meaning / fused): as cut .810 / .856; first line repeated as title .798 / .850;
  15% overlap read by the model .811 / .856; late chunking over 4,096 tokens .775 / .844. None helps.
- A heading joined to the block after it (built) cut 13-40% of the passages on titled sets and gained .006 on each
  leg.
- **Decided (owner, 2026-12-18): 200 words target, 400 at most, no overlap.**

## 5. Fusion

Each leg hands over its best 200 passages. Scores become z-scores within the leg (the word leg counts a zero for
each passage that holds none of the words, up to 200) and are summed with weights words 1, meaning 2.

- Equal weights: pplx .746, voyage .743, arctic .741. Weights 1:2: .767, .765, .753.
- A weight fitted on held-out sets puts .67-.75 on meaning for the leading models; 1:2 is best or near best for all
  14 models. The zeros add .001, never lose on a set, and repair the case of a single word candidate.

## 6. Runtime

Forward pass on the GPU, tokens per second at 64 texts of 256 tokens:

| Route | voyage-4-nano | pplx 0.6b | arctic-l | bekko a25m |
|---|---|---|---|---|
| Engine today (candle, bf16) | 149k | 64k | 116k | 489k |
| The same with two hand-fused kernels (prototype, needs `unsafe`) | 195k | 84k | | |
| PyTorch, bf16 | 154k | 67k | 207k | 680k |
| ONNX Runtime 1.32, CUDA provider, fp16 | 131k, NaN on real text | | 138k | |
| **TensorRT 10.16, fp16** | **350k** | 177k | 259k | 1,312k |

- **On real text** (4,000 passages in padded batches sorted by length): voyage 362k tokens/s = 1,140 passages/s,
  cosine to PyTorch .99997 (lowest .99977); pplx 160k = 515 passages/s (lowest cosine .9955, not investigated).
  The engine's runtime of today reaches 95k tokens/s on real text, about 300 passages/s.
- **The recipe for Qwen3-family models,** whose values pass the range of 16-bit floats (voyage about 70,000 in the last
  layer, pplx 305,000): divide the token embeddings and each layer's two output projections by 64 and each norm's
  epsilon by 64 squared, which leaves a pre-norm model exactly unchanged (cosine 1.0000000 in 32 bits); build the
  padding mask outside the model as a finite number; hold the norms in 32 bits. A plain fp16 build gives NaN, a
  bf16 build drifts (cosine .96-.99).
- **Where the time goes** in the engine today (voyage): rotary positions 25%, activation 8%, norms 5%, attention
  core 11% (43% at 2,048 tokens); with its matrix products alone it would reach 295k tokens/s. Voyage needs 201
  million multiply-adds a token, arctic-l 315, pplx 470, bekko 27. PyTorch's fastest matrix product ran at
  160 TFLOPS in 16 bits; by the same count TensorRT runs the three larger models at 141-166, so that figure is no
  ceiling.
- An engine file is built in about 40 s and holds 696 MB; it was tested for 8 to 512 tokens a text.
- **Decided (owner, 2026-12-18): TensorRT.** The worker runs on sessions and the packer writes the 16-bit graph
  (#186–#189); measured through the worker in #191.
- **Binding TensorRT through ONNX Runtime 1.32** ([engine.md](engine.md) 4; three tests on 2026-12-19). One
  method throughout: 4,000 real passages of up to 512 tokens, sorted by length, in batches of 64, compared with
  the same model in 32 bits. The bar: 344,000 tokens/s, no NaN, every vector at cosine .9997 or more.

  | Who builds the engine, from what | Who runs it | Tokens/s | NaN | Cosine, mean and lowest | Meets the bar |
  |---|---|---|---|---|---|
  | ONNX Runtime's TensorRT provider, 16-bit flag, the recipe's export | the same | 358,700-370,000 | 46 | .99993, .9956 | No: vectors |
  | The same, from an export with its precisions written in | the same | 351,000 | 47 | .999857, .9914 | No: vectors |
  | The same export, 16-bit flag off | the same | 91,900 | 0 | 1.000000, .999998 | No: it runs in 32 bits |
  | NVIDIA's TensorRT RTX provider 0.5.1, the same export | the same | 270,000-281,000 | 0 | .999993, .999965 | No: 78-82% of the speed |
  | ONNX Runtime's CUDA provider | the same | 110,400 | 0 | 1.000000, .999994 | No: speed |
  | TensorRT's own builder, typed, the same export | ONNX Runtime | 334,300 | 0 | .999993, .999969 | No: 97% of the speed |
  | TensorRT's own builder, typed, the lean export | ONNX Runtime | 346,100-353,900 | 0 | .999992, .999961 | **Yes** |
  | TensorRT's own builder, untyped, norms held by layer | ONNX Runtime | 349,500-354,000 | 0 | .999984, .999627 | No: one vector under .9997 |
  | TensorRT's own builder, typed, the lean export | ONNX Runtime from Rust, the `ort` crate | 359,100-362,500 | 0 | .999992, .999961 | **Yes** |
  | NVIDIA's TensorRT RTX provider, as a plugin library | ONNX Runtime from Rust, the `ort` crate | 270,100-281,900 | 0 | .999993, .999965 | The fallback |

  The export with its precisions written in is the recipe's in 16 bits with casts to 32 bits around all 49
  norms, the rotary angles and the pooling. The lean export keeps of each norm only the reduction in 32 bits (its
  power, mean, sum, root and reciprocal) and the two products after it in 16. The last three rows are means of
  five runs, the lean export over three builds; single runs scatter by 3%, so its margin over the bar is one to
  three in a hundred.

  - **ONNX Runtime costs nothing when it only runs an engine:** the typed engine gives 333,000 through it and
    332,000 on TensorRT alone, the lean one 346,000-354,000 and 335,000-352,000. The 362,000 measured earlier on
    TensorRT alone came by another method (batches of up to 256 rows, inputs already on the GPU, the best of three
    runs, another mix of text) and does not compare.
  - **ONNX Runtime 1.32 cannot build a typed engine on TensorRT 10:** its check of the TensorRT version is wrong
    (`tensorrt_execution_provider.cc`, lines 2396 and 3146), so it never asks for a network that follows the
    graph's types, and the casts of rows 1 and 2 were hints at best. The correction is merged
    ([onnxruntime 34339](https://github.com/microsoft/onnxruntime/pull/34339), 2026-11-17) and in no release. A
    build from source with it was not made: it needs the headers of NVIDIA's TensorRT SDK, whose download asks
    for a licence to be accepted by hand.
  - **Why the first rows gave NaN:** the first norm of the export has no epsilon, and with the embeddings divided
    by 64 a rare token's mean square falls under the smallest 16-bit number. Every norm's reduction must stay in
    32 bits; the provider's own fallback holds only the power and the mean.
  - **The RTX provider's bound is the provider:** a model all in 16 bits reaches 277,000 on it.
  - **The engine that meets the bar:** 696 MB, built in 17 to 21 s at optimization level 3 (level 5 and tiling
    bring nothing), bound to the GPU's model and the TensorRT version. ONNX Runtime runs it from a file of 419
    bytes that names it: one node of ONNX Runtime's kind for a provider's own context, the engine file in the
    same folder.
  - **From Rust** (a spike outside the repository, `ort` 2.0.0-rc.15 loading the 1.32 library at run time, five
    runs each): no `unsafe` in the program; plain runs with host tensors are as fast as bound device memory
    (within 0.4%), so the simple call is the one to build on. The crate is made for ONNX Runtime 1.31 and loads
    1.32 without complaint. The RTX provider comes as a plugin library that the environment registers, not as
    the crate's built-in type. TensorRT's provider needs cuDNN and cuBLAS beside it although nothing is built.
  - **Not tested:** a typed engine built by ONNX Runtime once the correction is released.
  - **Through the worker** (#191, 2026-12-21): the voyage-4-nano package at 1,024 dimensions, the 4,000 binding
    passages sent as token ids through the worker's protocol in batches of up to 64 rows, five runs each on the
    reference GPU with a quiet machine. Time to load is from starting the worker to its greeting; memory is what
    the worker holds above the idle GPU.

    | Route | Tokens/s, mean (range) | Cosine, mean and lowest | Time to load | GPU memory held |
    |---|---|---|---|---|
    | context: the engine built by TensorRT's builder | 377,695 (372,985-380,145) | .999990, .999919 | 3.05-3.09 s | 15.1 GiB |
    | rtx: the RTX provider after its first load | 284,454 (277,414-289,814) | .999990, .999758 | 5.11-5.61 s | 1.9 GiB |
    | rtx: first load, writing its context and kernels | 263,426 | .999990, .999758 | 8.17 s | 1.9 GiB |
    | cpu: ONNX Runtime's CPU provider, one thread (before #330) | 174 | 1.000000, 1.000000 | 5.12 s | none |
    | cpu: ONNX Runtime's CPU provider, 32 threads (all cores) | 1,119 (1,092-1,128) | 1.000000, 1.000000 | 4.07-4.62 s | none |

    The RTX route runs at 75% of the engine route. The package's own reference check (24 sentences on the CPU
    graph at load) passed also on the first package, whose binding passages sat at cosine .784 mean and .409
    lowest: the packer's rotary table gave its second half the wrong sign (#326). The CPU route was measured on
    the first 4 batches (256 passages, 49,992 tokens) in five runs each, because all 4,000 passages take about
    23 min at this speed; the one-thread figure is one run on the first batch. The worker now staffs the CPU
    session with the machine's cores (#330).

  - **The RTX file prepared ahead of time** (#277, 2026-12-21, ONNX Runtime 1.32's compile API with the
    TensorRT RTX provider 0.5.1): ModelCompiler with the provider's optimisation profile set to the route's
    shapes (min 1x8, opt 64x256, max 64x8192) compiled the package's 16-bit graph in 3.4 s into model_ctx.onnx
    (1.3 KB) and a binary NvTensorRTRTXExecutionProvider engine file of 701.8 MB, which holds the weights inside
    (the package's `weights.safetensors` are 692.9 MB and stay for the CPU route and recompiling). With the file
    under engines/rtx the worker loads it in 5.6 s on a first load and 5.1 s after (today's RTX route compiles
    and writes it at the first load in 8.2 s, then loads in 5.1-5.6 s), and answers 286,542 and 287,516
    tokens/s on the 4,000 passages: equal to the route's 284,454 of today, cosine .999990 mean, .999758 lowest.
    Without explicit profile shapes at compile time the blob ran 5% slower (308,060 against 292,710 tokens/s in
    the spike; 209,065 against 287,516 through the worker), so the profile belongs in the compile step.
  - **The RTX route in a sync** (#566, 2026-12-24, a first sync of 84,000 abstracts, 89,679 passages, the words
    in after three seconds, the reference GPU alone): the provider prepares itself for every batch shape at its
    first use, on the processor and in main memory, and runs slower kernels until it has. A sync sent a new
    shape with nearly every batch, and the worker's timing table, measured on each shape's first run, said the
    model was far slower than it is, so the batches stayed small.

    | | Passages a second | GPU busy while encoding | The worker's main memory |
    |---|---|---|---|
    | Batches of their own shape, the table timed cold | about 270 (28 to 506), not through in five minutes | 36% | 6.0 GiB, 11.2 at its peak |
    | Batches on a ladder of sizes | about 480 | 40% | 1.1 GiB |
    | The same, and each shape timed on its second run | 1,070 from the start, 1,260 once the first shapes are prepared | 93% | 0.6 GiB |

    The ladder: rows to 1, 2, 3, 4, 6, 8, 12 and on by the same two steps an octave, tokens to multiples of 32
    and above 512 to a sixteenth of the next power of two; the filling rows are copies of the first and their
    answers are dropped. The engine route and the CPU keep a batch's own shape. In the sync of ten million
    abstracts the route had given about 240 passages a second and a worker of 13 GiB (18 at its peak), against
    1,580 on the engine route. Two faults of the same route went with it: its kernels were written to
    engines/rtx and never read again, and a second session in one worker failed (a damaged context left the
    model on the CPU, "EP library is already registered"); with the mend the same damage is compiled over in
    14 s and the model stays on the route.
    - **Windows and Linux:** opens on Windows (spike: 307,900-308,060 tokens/s, cosine .999999 mean, .999314
      lowest). On Linux it could not be opened here: the Linux provider registers but exposes no device under
      WSL2 (known issue NVIDIA/TensorRT-RTX-EP-ABI #13); NVIDIA's documentation says a CPU-only AOT engine is
      portable to Windows and Linux on compute capability 8.6 and later. Not verified on bare-metal Linux.
    - **Built without a GPU:** NVIDIA's documentation says CPU-only AOT needs no GPU, but through ONNX Runtime
      1.32 the plugin offered no device with `CUDA_VISIBLE_DEVICES=-1` and add_provider rejects its name, so a
      compile step through ONNX Runtime needs a visible CUDA device; the file here was produced with the GPU
      visible and targets the default portable compute capabilities, not the device.
    - **Version refusal:** the 0.5.0 provider refused the 0.5.1 engine with "EP_FAIL: TensorRT EP could not
      deserialize engine from cache", its log naming TensorRT library 1.7.1.116 where the file wanted 1.8; the
      ONNX Runtime error is the same for any unreadable context, so the route must fall back to compiling from
      the graph when the prepared context fails, not by reading the message.
    - **Kernel cache:** NVIDIA's documentation binds it to GPU device properties and SKU, the exact TensorRT-RTX
      version, the operating system family, the driver's major version and version-or-newer, and the
      CUDA-in-Graphics state. Confirmed in one case: copied to another folder it is reused (session creation
      0.7 s against 3.0 s); one flipped byte makes the provider reject it (its Myelin cache deserialize
      error) and recompile the kernels (3.0 s) without failing. The cache is 1.5 MB; sift's route does not pass
      it when a context exists yet, so its load stays 5.1-5.6 s.
    - **GPUs the provider does not serve:** the portable engine covers compute capabilities 8.6, 8.9, 12.0 and
      12.1; Turing (RTX 20 series, 7.5) is not included by default (NVIDIA support matrix). Without an engine
      built for the card, the routes fall to the CPU: 1,119 tokens/s on 32 threads (#192), and with the GPU
      hidden the engine answered words in 26 ms and `status` said `ready on cpu`. A classic TensorRT engine
      built on that card would be served by the context route.
  - **Idle and loading again** (#192, 2026-12-21, one engine over a 40-passage home on the engine route): a
    search by words answered in 9-63 ms while the model loaded, its `partial` saying meaning was still loading.
    The model was ready 4.18 s after the call, both on a fresh server's first call and after an idle release,
    with the files in the system's file cache; a cold file cache was not separable on this machine. Five minutes
    after the last call the worker process was gone and the GPU's memory sat at its idle baseline (681 MiB from
    16,099 MiB), while the engine kept serving words. The 20 s lead did not reproduce: words answered at once
    in every case.
  - **The shape of the engine** (#566, 2026-12-24; outside the repository, through TensorRT's own builder with the
    settings of sift's command, every other job on the machine held). Each engine is built in one process and timed
    in a fresh one, as sift runs it: a process that has just built an engine runs short batches up to 40% slower,
    by chance, which made a first table of 372 builds wrong in its speeds; its memory figures stand. Speed is
    weighted by the real lengths of abstracts (median 200 tokens) and of full 4 KiB passages (median 971, longest
    3,451), each length at its best batch.

    | Largest shape, rows × tokens | GPU memory held | Thousand tokens/s on abstracts | On long passages |
    |---|---|---|---|
    | 4 × 4,096 | 1.1 GB | 361 | 395 |
    | 8 × 4,096 | 1.5 GB | 448 | 421 |
    | 16 × 4,096 | 2.4 GB | 468 | 414 |
    | 32 × 4,096 | 4.2 GB | 493 | 417 |
    | 64 × 4,096 | 7.7 GB | 493 | 414 |
    | 64 × 8,192, the shape until then | 14.7 GB | 488 | 412 |

    Memory follows the tokens of the largest shape: about 0.65 GB and 29 KB a token, and sift's worker holds half
    a gigabyte more. Speed is flat from 16 rows up: the best batch holds about 4,096 tokens at every length (16
    rows of 256 tokens run at 510, 64 rows at 417), and a larger batch loses 10 to 30% a token. Two builds of one
    shape agree within 2%. An engine is best tuned for min(rows, 16) rows of 256 tokens: at 4 and 8 rows another
    tuning costs up to a quarter, from 16 rows up at most 4%. A short and a long engine together lose to one
    engine of like memory. A full GPU spills into the system's memory on Windows without an error, and the engine
    then ran four times slower. As sift's own command builds it, the engine of 64 × 4,096 ran a sync of 89,679
    passages in 61 s and held 8.2 GB, where the engine of 64 × 8,192 took 64 s and held 15.6 GB. Since the worker
    runs a call in batches of the tuned area, the same sync takes 56.3 s where it took 61.5 s (three runs each,
    in turn, on a quiet machine). On engines built at a rung (2026-12-25, three runs each, in turn, quiet) the
    sync took 62.7, 62.9 and 63.9 s at 16 rows with 3.6 GB of the GPU in use, 56.7, 57.0 and 57.0 s at 32 rows
    with 5.4 GB, and 56.6, 56.5 and 56.7 s at 64 rows with 9.0 GB. So 32 rows are as fast as 64 and hold 3.6 GB
    less; 16 rows are 11% slower, since short rows then fill a batch to a quarter of the tuned area. The ladder
    therefore ends at 32 rows, and an engine built without a size is that one. Not measured yet: a second kind
    of GPU.
  - **The shape of the ranking engine** (2026-12-24, measured the same way): it holds 0.62 GB and 12 KB a token:
    0.74 GB at 20 rows of 512 tokens, 1.22 GB at 100 rows. The 20 pairs of one phrasing take 11 ms at 384 tokens
    and 15 to 16 ms at 512, alike from 16 rows up and whatever the tuning. Its best call holds 5,000 to 7,000
    tokens: one call of 100 pairs of 384 tokens takes 80 ms, five calls of 20 take 56 ms. Through sift
    (2026-12-25, five phrasings, 100 pairs of about 270 tokens, three rounds in turn, quiet) the ranking step
    took 48.1, 49.5 and 49.0 ms on an engine of 20 rows and 48.2, 48.4 and 49.6 ms on one of 100 rows, and the
    engine of 20 rows held 0.5 GB less: it is the one built where no size is asked for.

## 7. The engine end to end

Commit c29e26e with voyage-4-nano on candle, the 12 sets through the HTTP door:

- Quality: mean .757 against .767 for the same model, dimensions and cutter in the harness (the table of (2) was
  made before headings joined their blocks). Eleven sets agree within about .01; on GerDaLIR 39 of 400 queries
  exceed the engine's 2,000-character query limit.
- A search: median 13-26 ms, 95th percentile 31-44 ms (sets of up to 25,000 passages).
- A sync with the model: 270-735 passages/s, 75-80% of what the model does alone. A sync without a model:
  33,000-58,000 passages/s, so the model is nearly the whole cost.
- Gate: 698 tests, every line covered; word search equals the exhaustive reference scorer.

Feed on 100,000 public passages (2026-12-21, #193; 100,394 passages from the 12 public sets, 21,156,009
tokens, voyage-4-nano package on the engine route, five runs each before and after; meaning seconds are the sync's
elapsed time minus the model startup of 4.32/4.34 s measured on a tiny sync and the words-only sync of 1.43/1.39 s;
GPU utilisation sampled once a second, steady mean after the startup samples; a search asked once a second
through the HTTP door with size 4,000):

| Measure | Before #193 | After #193 |
|---|---|---|
| Sync meaning tokens/s (share of the worker alone 377,695) | 320,361 (84.8%; 81.1-85.0) | 362,571 (96.0%; 95.2-96.6) |
| GPU busy, steady mean | 94.7% (93.6-95.4) | 97.1% (96.1-97.8) |
| Search during sync, largest wait | 158.9 ms (115.6-248.3) | 58.9 ms (55.2-71.5) |
| Search during sync, 95th percentile | 69.3 ms (66.9-95.2) | 46.4 ms (41.5-53.9) |

The worker's timing measure uses token shapes of 8 and 64 tokens, inside the TensorRT engine's profile minimum.

First build of 1 million public abstracts (2026-12-21, #194; 1,048,889 passages from the public OpenAlex copy,
voyage-4-nano package on the engine route): before #194 516.9 s with GPU busy 93.9% over the run; after #194
501.6 s with GPU busy 95.7%. Meaning began with the first published segment, saving the word phase of about 15 s;
all passages encoded and the sync ended whole in both.

First build of ten million public abstracts (2026-12-21, #203; the approved public copy, 11,638,420 documents,
12,418,123 passages, voyage-4-nano package on the engine route, fresh home, watched once a second from outside):
7,582 s (2 h 6 m); all 12,418,123 passages encoded, 214,447 dropped without text; GPU busy mean 96.8% (64.0% in
the first minute, 96.9% over the first ten minutes, 98.0% after an hour), GPU memory mean 17.2 GB (max 22.0 GB).
The sync published 3,930 manifests; the store ended with 14 segments and 26 catalog files (44 catalog files at
most during the run). `sift.exe` plus `sift-model.exe` RSS mean after the first minute was 4.17 GB (p50 4.13 GB),
peak 5.97 GB at 9.7 s and 5.73 GB at 96 s; besides the 512 MiB block cache that is about 3.66 GB steady and 5.5 GB
at peak. During the sync the live manifest reported 203 segments at 3 min 38 s and `seg/` held up to 706 files
(about 235 segment sets), so a search then met more than 64 segments (#345); final segment count 14. Cold open
(serve start to door) was 65 ms median (five runs 64-68 ms) against 24 ms (22-47) for the fresh 100,394-passage
store (#346); first words search 196 ms (182-203) against 41 ms (33-57); first answer 263 ms against 64 ms;
model ready 5.16 s after the first search. A `/v1/status` call took 14.8 s at 10M against 28 ms at 100k because
its field summaries scan the documents (#350). Then 1,000 public queries through the HTTP door, ranker unset: 0
errors, 0 empty, 0 partial, 0.99 s mean, p50 0.90 s, p95 1.70 s, 2.60 s largest; segments before and after 14;
RSS 1.77 GB with worker. A 100,394-passage fresh build took 63.6 s, ended with 3 segments and 32 manifests. Peak
host memory above 4 GB besides the cache is #347; the merge memory and a kill and restart were not isolated at 10M.
After #346 the same five-run cold check gave door ready 43.1 ms (42.0-43.7) at 10M against 22.4 ms (22.0-34.8) at
100k, and first search 42.2 ms (29.8-63.8) against 24.6 ms (17.5-26.6), both within factor two; the speed locks
count open bytes and first-search pointers deterministically.

### A store of 12.4 million passages, 2026-12-23

The ten million public abstracts (12,418,124 passages, 16 segments, every passage encoded, vectors by cluster), the
programs of v4 at `3ff76a25`, a quiet machine, the embedding model on the GPU; 1,000 public questions of the twelve
evaluation sets through the HTTP door, `size` 4000.

| | p50 | p95 | largest |
|---|---|---|---|
| First round after the store is opened | 294 ms | 1,440 ms | 2,329 ms |
| Second round | 244 ms | 1,347 ms | 2,210 ms |
| Second round, questions of up to 8 words | 200 ms | 315 ms | 414 ms |
| Second round, questions of 16 to 32 words | 1,160 ms | 1,564 ms | 1,845 ms |

The door answered 205 ms after the engine started, `status` took 159 ms, the model was warm after 9 s, the engine
held 1.6 GB. A first sync of the same abstracts with the model, sampled every second, was cut at 21% of its encoding
by a crash of the machine: all passages known after 311 s, until then the engine at a median of 4.53 GiB, p99 5.30,
largest 5.35, and at most 51 live segments; then 13 segments, 3.0 GiB and 1,944 passages a second.

### What a question reads, by section, 2026-12-23

Counted, not timed (#212): the same store as above, 1,000 public questions of the twelve sets by words alone, `size`
4000, in four parts of 250, each part from an opened store with an empty block cache (512 MiB). In KiB a question:
"used" is what the readers asked for, a block counts once a question, and "read" is what came from the files.

| Section | Used | In blocks of 64 KiB | Used of it | In blocks of 4 KiB | Used of it | Read cold, times / KiB |
|---|---|---|---|---|---|---|
| Word file, hits (the word lists) | 24,984 | 37,605 | 66% | 26,477 | 94% | 207 / 13,310 |
| Word file, heads of the lists | 1,470 | 12,542 | 12% | 2,195 | 67% | 82 / 5,929 |
| Word file, dictionary | 820 | 11,331 | 7.2% | 1,564 | 52% | 44 / 2,925 |
| Word file, rows | 6.9 | 11,361 | 0.06% | 754 | 0.9% | 105 / 6,713 |
| Text file, frames of text | 86.5 | 296 | 29% | 99.6 | 87% | 3 / 295 |
| Text file, where a document lies | 1.4 | 730 | 0.19% | 48.2 | 2.9% | 11 / 701 |
| Text file, where its frames lie | 0.1 | 200 | 0.04% | 13.2 | 0.6% | 2 / 108 |
| Text file, marks | 1.0 | 729 | 0.13% | 47.7 | 2.0% | 11 / 704 |
| Catalog, entries | 758 | 4,770 | 16% | 1,060 | 72% | 46 / 3,252 |
| Catalog, rows | 122 | 850 | 14% | 167 | 73% | 11 / 818 |
| Catalog, sieve of the paths | 56.8 | 57.9 | 98% | 56.9 | 99.9% | 0 / 57 |
| All | 28,307 | 80,471 | 35% | 32,482 | 87% | 522 / 34,811 |

- A question touches blocks of 78.6 MiB, so the cache is turned over about every six questions and the second round
  reads as much as the first: 33.6 and 34.0 MiB.
- Five sections use under a tenth of the blocks read for them: the rows and the dictionary of the word files, and in
  the text files the places of documents and of frames and the marks. The heads of the word lists and the
  entries and rows of the catalog use 12 to 16%.
- With these eight in blocks of 4 KiB a question would touch 42.8 MiB, of which 36.7 are the word lists. Their
  checksums take 0.87 bytes of memory a passage in place of 0.05. Built by #491 (M5.14).
- The sections of clustered vector files lie in blocks of 4 KiB already. For 20 of the questions, warm: members and
  sign bits 43.5 of 76.8 MiB used (57%), codes 3.1 of 12.3 MiB (25%). Section 16 has the counts at 64 KiB.

Replayed for #491, 2026-12-24: the reads of 300 of these questions against a model of the block cache (512 MiB,
empty at the start), over the same store. A question reads from the files:

| Layout | Reads | KiB |
|---|---|---|
| Every section above in blocks of 64 KiB | 557 | 37,242 |
| The eight sections in blocks of 4 KiB, kept in the cache (built) | 549 | 11,844 |
| The same eight, read past the cache | 854 | 13,765 |
| Only the five that use under a tenth, kept in the cache | 576 | 22,077 |
| The eight and the word lists, kept in the cache | 1,054 | 7,303 |

What is still 64 KiB is read whole by those who walk it; merges, folds and the sync's walk over the catalog read the
small blocks 64 KiB ahead, so their reads stay as they were. Counted on a model, not timed.

## 8. Sizes

Bytes per passage after a sync without a model, on samples of eight kinds of collection (20,000 records or 500
files each):

| Collection | Passages per document | Text | Word index | Catalog per document |
|---|---|---|---|---|
| Paper abstracts with many fields | 1.03 | 1,153 | 889 | 88 |
| Paper abstracts with few fields | 1.00-1.08 | 923-961 | 463-745 | 90-95 |
| Question and answer threads | 3.0-3.5 | 698-741 | 434-510 | 107-125 |
| Court rulings, statutes | 10-16 | 563-626 | 455-523 | 107-131 |
| Developer documentation | 10.7 | 454 | 307 | 125 |

- The word index splits into dictionary 113-427, postings 235-289 and range heads 100-166 bytes per passage: on the
  field-rich abstracts the dictionary is 48% of it.
- On the earlier mixed samples text was compressed one document at a time (LZ4) to .58-.74 of its size.
- Measured 2026-12-20 (M5.05) on two corpora: one million public abstracts (1,068,108,139 text bytes, 1,000,125
  passages) and 90,654 field-rich records (102,939,066 text bytes, 90,853 passages). Each run was sequential and
  single-threaded over 32,768-record segments; stored size includes frame payloads, the 24-byte frame index per
  frame and any trained dictionary; write is per segment including compression and payload write, with dictionary
  training shown separately; span read is median / p95 over sampled passages (warm decodes a resident frame, cold
  reads the frame from the file and decodes); peak memory is the process peak working set. Level 3 is the zstd
  default.

One million public abstracts:

| Layout | Codec | Level | Ratio | Bytes/passage | Write ms | Train ms | Warm µs (median / p95) | Cold µs (median / p95) | Peak MB |
|---|---|---|---|---|---|---|---|---|---|
| LZ4 per document | lz4_flex | — | 0.7799 | 832.9 | 124.2 | -0 | 0.3 / 1.2 | 3.3 / 13.3 | 88 |
| LZ4 per document | lz4 C | — | 0.7763 | 829.1 | 115.9 | -0 | 0.3 / 1.1 | 3.4 / 10.9 | 98 |
| Zstd 64 KiB frames | zstd C | 1 | 0.4009 | 428.1 | 92.9 | -0 | 44.5 / 70.2 | 52.3 / 99.4 | 74 |
| Zstd 64 KiB frames | mzstd | 1 | 0.4009 | 428.1 | 93.3 | -0 | 35.6 / 63.6 | 42.6 / 67.9 | 95 |
| Zstd 64 KiB frames | structured-zstd | 1 | 0.4008 | 428.1 | 97.4 | -0 | 36.7 / 56.4 | 43.8 / 62.9 | 104 |
| Zstd 64 KiB frames | zstd C | 3 | 0.3796 | 405.4 | 111.5 | -0 | 47.2 / 52.3 | 54.0 / 72.5 | 74 |
| Zstd 64 KiB frames | mzstd | 3 | 0.3796 | 405.4 | 115.0 | -0 | 37.2 / 40.3 | 44.0 / 60.2 | 96 |
| Zstd 64 KiB frames | structured-zstd | 3 | 0.3795 | 405.3 | 122.0 | -0 | 37.1 / 58.6 | 44.1 / 68.9 | 104 |
| Zstd 64 KiB frames | zstd C | 9 | 0.3606 | 385.1 | 499.0 | -0 | 51.2 / 55.7 | 58.2 / 73.0 | 74 |
| Zstd 64 KiB frames | mzstd | 9 | 0.3606 | 385.1 | 476.4 | -0 | 38.2 / 42.5 | 44.6 / 59.2 | 96 |
| Zstd 64 KiB frames | structured-zstd | 9 | 0.3606 | 385.1 | 505.6 | -0 | 37.5 / 47.2 | 44.3 / 71.6 | 104 |
| Zstd document + dictionary | zstd C | 1 | 0.4431 | 473.2 | 173.4 | 200 | 6.3 / 8.8 | 9.4 / 18.7 | 100 |
| Zstd document + dictionary | mzstd | 1 | 0.4431 | 473.2 | 191.1 | 195 | 1.9 / 4.0 | 5.4 / 14.0 | 100 |
| Zstd document + dictionary | structured-zstd | 1 | 0.4431 | 473.2 | 211.6 | 198 | 8.0 / 10.7 | 11.0 / 19.2 | 149 |
| Zstd document + dictionary | zstd C | 3 | 0.3890 | 415.5 | 190.3 | 197 | 6.2 / 8.6 | 9.4 / 17.7 | 100 |
| Zstd document + dictionary | mzstd | 3 | 0.3890 | 415.5 | 201.2 | 195 | 1.9 / 4.2 | 5.4 / 13.8 | 101 |
| Zstd document + dictionary | structured-zstd | 3 | 0.3795 | 405.3 | 244.6 | 192 | 7.8 / 12.4 | 10.8 / 20.4 | 148 |
| Zstd document + dictionary | zstd C | 9 | 0.3664 | 391.3 | 946.6 | 196 | 6.1 / 8.7 | 9.4 / 17.6 | 100 |
| Zstd document + dictionary | mzstd | 9 | 0.3664 | 391.3 | 922.8 | 196 | 1.8 / 4.6 | 5.5 / 15.0 | 101 |
| Zstd document + dictionary | structured-zstd | 9 | 0.3664 | 391.3 | 968.9 | 201 | 7.7 / 11.1 | 11.0 / 21.6 | 150 |

Field-rich records:

| Layout | Codec | Level | Ratio | Bytes/passage | Write ms | Train ms | Warm µs (median / p95) | Cold µs (median / p95) | Peak MB |
|---|---|---|---|---|---|---|---|---|---|
| LZ4 per document | lz4_flex | — | 0.8013 | 907.9 | 116.2 | -0 | 0.3 / 1.1 | 3.1 / 11.1 | 80 |
| LZ4 per document | lz4 C | — | 0.7971 | 903.1 | 109.7 | -0 | 0.3 / 1.1 | 3.6 / 19.1 | 89 |
| Zstd 64 KiB frames | zstd C | 1 | 0.3839 | 435.0 | 87.2 | -0 | 41.7 / 45.7 | 49.7 / 65.9 | 66 |
| Zstd 64 KiB frames | mzstd | 1 | 0.3839 | 435.0 | 89.6 | -0 | 33.7 / 39.2 | 40.1 / 52.1 | 85 |
| Zstd 64 KiB frames | structured-zstd | 1 | 0.3839 | 434.9 | 96.9 | -0 | 35.1 / 42.7 | 43.1 / 49.7 | 90 |
| Zstd 64 KiB frames | zstd C | 3 | 0.3612 | 409.3 | 105.2 | -0 | 48.8 / 52.5 | 55.2 / 77.0 | 66 |
| Zstd 64 KiB frames | mzstd | 3 | 0.3612 | 409.3 | 110.8 | -0 | 35.2 / 39.5 | 42.0 / 58.2 | 86 |
| Zstd 64 KiB frames | structured-zstd | 3 | 0.3611 | 409.1 | 114.2 | -0 | 36.3 / 43.1 | 42.5 / 51.9 | 91 |
| Zstd 64 KiB frames | zstd C | 9 | 0.3399 | 385.2 | 498.3 | -0 | 49.5 / 52.4 | 55.6 / 68.3 | 65 |
| Zstd 64 KiB frames | mzstd | 9 | 0.3399 | 385.2 | 457.6 | -0 | 36.0 / 54.8 | 43.7 / 56.1 | 86 |
| Zstd 64 KiB frames | structured-zstd | 9 | 0.3400 | 385.2 | 493.4 | -0 | 36.0 / 43.0 | 43.1 / 60.4 | 91 |
| Zstd document + dictionary | zstd C | 1 | 0.4353 | 493.3 | 163.3 | 210 | 6.4 / 8.4 | 9.3 / 17.0 | 90 |
| Zstd document + dictionary | mzstd | 1 | 0.4353 | 493.3 | 181.1 | 209 | 2.0 / 4.2 | 5.4 / 11.6 | 90 |
| Zstd document + dictionary | structured-zstd | 1 | 0.4353 | 493.2 | 197.4 | 200 | 7.7 / 9.9 | 10.2 / 19.1 | 130 |
| Zstd document + dictionary | zstd C | 3 | 0.3774 | 427.6 | 193.7 | 201 | 6.2 / 8.6 | 9.8 / 20.8 | 91 |
| Zstd document + dictionary | mzstd | 3 | 0.3774 | 427.6 | 189.5 | 202 | 1.9 / 3.9 | 5.5 / 14.3 | 91 |
| Zstd document + dictionary | structured-zstd | 3 | 0.3679 | 416.9 | 221.2 | 198 | 7.4 / 11.1 | 10.7 / 16.5 | 130 |
| Zstd document + dictionary | zstd C | 9 | 0.3527 | 399.7 | 927.6 | 202 | 6.0 / 9.6 | 9.3 / 21.5 | 91 |
| Zstd document + dictionary | mzstd | 9 | 0.3527 | 399.7 | 921.3 | 208 | 1.9 / 4.4 | 5.4 / 13.0 | 91 |
| Zstd document + dictionary | structured-zstd | 9 | 0.3527 | 399.6 | 955.4 | 202 | 7.7 / 10.9 | 10.7 / 18.2 | 131 |

- Spans across 64 KiB frames stay under 0.1 ms even at p95 (37-58 us median), while cutting stored text ~52% against
  LZ4: .36-.40 against .78-.80. Level 3 writes a segment in about the time LZ4 does (111-122 ms vs 116-124 ms);
  level 9 saves about 5% more but writes 4.4x slower (458-506 ms). Per-document dictionaries were not smaller at
  the same level, cost 192-220 ms training per segment and needed 60x more frame-index entries (1,000,000 vs
  16,468); their 2-11 us span reads are far below the bar and do not pay for that.
- The zstd C binding, mzstd and structured-zstd produced the same stored sizes for the same level (mzstd
  byte-identical to zstd 1.6.0); mzstd decoded fastest and used 20-30 MB more memory than C, structured-zstd used
  30-45 MB more. The C binding brings BSD-3-Clause and BSD-2-Clause licences not in deny.toml and a C build;
  mzstd is MIT OR Apache-2.0 and safe Rust.
- Decision (owner, 2026-12-20): text is stored as Zstandard frames of 64 KiB that span documents, level 3 by
  default (1-9 allowed), with the pure-Rust mzstd crate; per-document dictionaries are not built and the C binding
  is not added. Built with #210; LZ4 left with #309.
- Hedged 2026-12-20: mzstd 0.2.17 (published 2026-11-26), the newest release at least seven days old, replaced
  0.2.18 (published 2026-12-17). On the million-abstract corpus both gave identical stored bytes (405,463,392;
  ratio .37961); five full runs each gave median (range): segment write 113.6 (113.1-114.3) vs 112.9
  (112.5-113.6) ms for 0.2.17 vs 0.2.18, warm median 36.7 vs 36.5 us, warm p95 40.3 vs 40.7 us, cold median 43.1
  vs 43.1 us, cold p95 57.3 vs 58.9 us, peak 95.8 vs 95.9 MB. Every frame the store writes is decoded by
  ruzstd 0.9.1 in the test suite, and an audit entry must name its crate's publish date, at least seven days old.
- Vectors add 1,152 bytes per passage at 1,024 dims (3).
- The four tool definitions hold 3,919 characters, 958 tokens with cl100k_base; the server's instructions 251
  characters.

Ten million public abstracts with the voyage-4-nano package (2026-12-21, #203): 12,418,123 passages from
11,638,420 documents, store 38.11 GB (35.5 GiB), 3,069 bytes a passage: vectors 14.31 GB (1,152 bytes a passage),
text 12.70 GB (1,023), word index 9.70 GB (781) and catalog 1.41 GB (121 bytes a document); 14 segments, 3930
manifests, 26 catalog files.

## 9. A reference knowledge base

The knowledge base sift 4 is sized for, as sift 3 holds it: 79 million documents (45 million paper abstracts, 33 million
question and answer threads, 1 million laws, rulings and developer documents), cut by sift 3 into 103 million
passages of up to 3,000 characters. Estimated for sift 4 from the samples of (8), within about 10%:

| | Now | With the changes of [storage.md](storage.md) |
|---|---|---|
| Passages | 135 million | the same |
| Sources | about 190 GB | |
| Text | 114 GB | about 60 GB |
| Word index and catalogs | 90 GB | about 55 GB if 350 bytes a passage are reached [P] |
| Vectors at 1,024 dims (512) | 156 GB (78 GB) | the same |
| **Store** | **about 360 GB** | about 270 GB |

Encoding takes about 33 hours at the measured 1,140 passages/s and more than five days at the 300 passages/s of the
engine's runtime of today (arithmetic from (6)). The sign bits alone hold 17 GB.

## 10. Carried over from sift 3

Measured on its code on the same machine; only the numbers are reused.

- Listing 94,367 files: 2.5 s with one thread and a second call per file, 0.35 s from directory entries in parallel.
- A full scan of the one-bit codes of 46 million passages: 96 ms.
- Plain 8-bit vectors found .962-.974 of the true neighbours, 16-bit floats .996.
- A cross-encoder on 80 passages of up to 3,000 characters: 284 ms on the GPU, 27 s on a CPU; alone it scored .760
  where the cosine scored .840 on scientific text.
- One loop for tokenizing, batching, forward pass and writing left the GPU 80% busy.
- Searches during a bulk run took 1.8-3.3 s against 0.4-0.8 s idle when bulk work yielded only inside a model call.

## 11. Why Rust

Decided by the owner on 2026-12-18 after the first engine. What it rests on: two binaries without an interpreter
or a collector pause inside a deadline; a sync without a model at 33,000-58,000 passages/s on all cores and a
search in 13-26 ms (7); vectors equal to the reference implementation's (1); a gate that holds every line under
test and bans panics, unchecked indexing and `unsafe` in the engine.

## 12. Not measured

- Vector and word search beyond 25,000 passages a set; the store beyond samples; a first build at full size; 100
  searches a second; a search while a sync runs at full load; what a killed sync costs to resume.
- A query in one language against documents in another.
- The model on a CPU, on other GPUs than the one above, and texts longer than 512 tokens on TensorRT.
- TensorRT inside the engine, and the tokenizer's share of a sync at that speed.
- Any agent solving tasks through the four calls: the interface rests on cited studies and on the owner's use of
  sift 3.
- Inflections and compounds for German words, and the optional parts of [scope.md](scope.md).
- Any reading model for scans and figures on TensorRT ([documents.md](documents.md)), and the time to load a model
  again after it left the GPU.

## 13. Ranking models

A screen of open ranking models, each as a TensorRT engine in 16 bits (norms held in 32) whose scores were checked
against PyTorch in 32 bits. Every model ranks the 50 best fused passages of each query (voyage-4-nano at 1,024
dims, the fusion of (5)) on 3,633 queries of the 12 sets. "Alone" puts the model's order in place of the fused
one; "blended" adds the model's z-score to the fused z-score. Numbers are changes of fused nDCG@10 (.766); time is
one call of the engine for 50 or 20 passages of up to 512 tokens, without the tokenizer (20-35 ms for 50 passages
on one thread of the harness).

| Model | Parameters | Alone, 50 | Blended, 20 | Blended, 50 | Sets worse | ms for 50 | ms for 20 |
|---|---|---|---|---|---|---|---|
| ms-marco-MiniLM-L6 (English) | 23 M | -.108 | -.001 | -.001 | 7 of 12 | 24 | 9 |
| hs-rerank-1 | 114 M | +.002 | +.020 | +.024 | 1 | 25 | 10 |
| mmarco-mMiniLMv2-L12 | 118 M | -.042 | +.016 | +.017 | 4 | 38 | 17 |
| Horizon multilingual-reranker-small | 141 M | +.002 | +.023 | +.025 | 1 | 58 | 23 |
| gte-multilingual-reranker-base | 306 M | +.003 | +.022 | +.023 | 1 | 80 | 32 |
| Horizon multilingual-reranker-base | 308 M | +.009 | +.025 | +.027 | 0 | 113 | 42 |
| gte-reranker-modernbert-base | 150 M | -.025 | +.014 | +.015 | 2 | 116 | 44 |
| bge-reranker-v2-m3 | 568 M | +.007 | +.025 | +.028 | 1 | 162 | 65 |
| mxbai-rerank-base-v2 | 494 M | -.033 | +.014 | +.015 | 2 | 181 | 70 |
| Qwen3-Reranker-0.6B | 596 M | +.009 | +.022 | +.025 | 1 | 248 | 93 |
| mxbai-rerank-large-v2 | 1,544 M | +.004 | +.027 | +.031 | 1 | 483 | 184 |

Blended at 50, by kind of text:

| Model | Science | Finance | German | Law | Long |
|---|---|---|---|---|---|
| hs-rerank-1 | +.015 | -.007 | +.046 | +.018 | +.029 |
| mmarco-mMiniLMv2-L12 | +.004 | -.013 | +.048 | +.010 | +.019 |
| Horizon small | +.014 | -.002 | +.056 | +.015 | +.023 |
| gte-multilingual-base | +.016 | +.033 | +.045 | +.010 | +.011 |
| Horizon base | +.017 | +.006 | +.057 | +.019 | +.020 |
| gte-modernbert-base | +.021 | +.036 | +.002 | +.006 | +.020 |
| bge-reranker-v2-m3 | +.011 | +.001 | +.061 | +.022 | +.031 |
| mxbai-base-v2 | +.023 | +.013 | +.016 | +.004 | +.007 |
| Qwen3-0.6B | +.018 | +.022 | +.051 | +.006 | +.022 |
| mxbai-large-v2 | +.053 | +.023 | +.036 | +.008 | +.005 |

- **Limits:** the three models that answer yes or no were run on fewer queries: mxbai-base and Qwen3-0.6B on every
  second (1,818), mxbai-large on every fourth (910). On the 910 queries all share, the order holds: mxbai-large
  +.031, bge-v2-m3 and Qwen3-0.6B +.025, both Horizon models +.024, hs-rerank-1 +.022, gte-multilingual +.018,
  mxbai-base +.017, mMiniLM +.013. The engines equal PyTorch (Pearson .9999 or better) but for Qwen3-0.6B (.989,
  rank correlation .951) and mxbai-large (.994, .985), whose numbers carry that loss. Differences below about .005
  are noise (1).
- **Not measured:** Qwen3-Reranker-4B and zerank-2 (4 billion parameters each): the engine build ran out of the
  GPU's 24 GB twice; by the times above a call for 50 passages would take over a second. Prism-Qwen3.5-Reranker:
  its layers of linear attention use an operator the ONNX exporter does not hold. Gated models and models under a
  non-commercial licence were left out before the screen.
- **Chosen** by the owner on 2026-12-18: Horizon multilingual-reranker-base at 20 passages (+.025 in 42 ms; by
  kind: science +.015, finance +.006, German +.055, law +.016, long +.018), the only model that improved every
  set.
- **Through the engine** (#198, 2026-12-21): Horizon multilingual-reranker-base packed as a ranking package: the
  GPU graph in 16 bits with layer norms, GELU, mean pooling and the prediction head held in 32 bits (kept
  reductions, as the embedding family does; the recipe keeps at most 512 tokens and the engine spans 1 to 100
  pairs of up to 512 tokens, profile 1x8, 20x384, 100x512). On 44 fixed pairs from the public sets against
  PyTorch in 32 bits: the same order on all 44 pairs on the RTX route, and one swap on the engine route of a
  near tie whose reference gap is .0019 of the span 7.6; the largest logit difference is .0277 (mean .0058) and
  the largest difference of the 0-1 relevance score (the logit's sigmoid) is 4e-6; the CPU route is at 1e-5.
  The engine is 619 MB, built in 22 s; the engine route loads in 3.1 s and ranks the 44 pairs in 34.4 ms
  (1,279 pairs/s); the RTX route loads in 6.1 s with its context (10.2 s a first compile from the graph) and
  ranks them in 34.5 ms (1,277 pairs/s) after the first call's JIT of 0.61 s; the CPU route loads in 4.1 s and
  scores 2.5 pairs/s on 32 threads.
- **Through the engine on the 12 sets** (#200, 2026-12-21): each set's corpus synced into a collection of a fresh
  home, every query asked through the HTTP door with deadline 20 s and size 200,000, once with the ranker unset and
  once with the Horizon package set. 3,633 queries, one thread, the engine route for both models (17.8 GiB GPU).
  The ranker was never left out (`partial` said so 0 times); 16 queries were re-quoted after the HTTP door refused a
  quote, and 4 of 3,633 (0.1%) were refused in both modes and count as 0.

  | Set | Queries | Fused | Ranked | Gain | Fused ms p50 | Fused ms p95 | Ranked ms p50 | Ranked ms p95 |
  |---|---|---|---|---|---|---|---|---|
  | scifact | 300 | .7590 | .7741 | +.0150 | 31.6 | 49.0 | 68.6 | 85.8 |
  | nfcorpus | 323 | .3968 | .4027 | +.0059 | 29.1 | 43.8 | 63.1 | 84.0 |
  | litsearch | 400 | .6651 | .6958 | +.0307 | 43.2 | 59.9 | 73.0 | 91.3 |
  | arxivsub | 49 | .9006 | .9187 | +.0181 | 32.0 | 49.2 | 55.9 | 91.7 |
  | fiqa | 400 | .5662 | .5725 | +.0064 | 40.9 | 59.9 | 74.6 | 96.1 |
  | germanquad | 500 | .9812 | .9891 | +.0079 | 30.3 | 48.4 | 62.4 | 80.9 |
  | miracl-de | 305 | .6133 | .7254 | +.1121 | 42.0 | 64.0 | 70.3 | 96.1 |
  | germangov | 356 | .8745 | .9131 | +.0386 | 14.5 | 32.0 | 43.1 | 62.4 |
  | legalquad | 200 | .8857 | .9131 | +.0274 | 19.7 | 37.8 | 61.7 | 80.1 |
  | gerdalir | 400 | .7234 | .7294 | +.0059 | 51.0 | 82.7 | 76.6 | 98.5 |
  | mldr-de | 200 | .7855 | .8169 | +.0314 | 31.3 | 189.6 | 68.5 | 93.3 |
  | mldr-en | 200 | .9756 | .9832 | +.0076 | 31.0 | 50.3 | 69.4 | 92.3 |
  | **Mean** | **3,633** | **.7433** | **.7679** | **+.0247** | **32.6** | **60.0** | **66.3** | **90.9** |

  The ranked search's 95th percentile is under 100 ms on every set (overall 90.9 ms; the largest per set is 98.5 ms);
  the fused mldr-de p95 of 189.6 ms comes from its long phrase queries and the large answer without ranking. The gain
  matches the screen's .025.
- **What it shows:** alone, no model gains more than .009 and four lose, so the score is blended, never put in
  place of the fused one. Blended, the gain is nearly flat in size: 114 million parameters give +.024 in 25 ms,
  1.5 billion +.031 in 483 ms. The 20 best passages give five sixths of the gain of 50 in two fifths of the time.
  German gains most with every multilingual model; on finance only the two gte models and the yes-or-no models
  gain.
- **Screened again, 2026-12-23** (PyTorch in 16 bits on the same 50 candidates; times taken beside other jobs):
  LAMAR-600m (568 M) alone +.016, blended +.024 at 20 and +.027 at 50, 127 ms for 50; KaLM-Reranker Nano R2
  (786 M, its base model gated) alone +.015, blended +.025 and +.029, 689 ms; the chosen model run the same way
  +.009, +.025 and +.027 in 109 ms. Neither gains more than noise in the blend. **Decided again (owner,
  2026-12-24): Horizon multilingual-reranker-base stays.**
## 14. Test runner

The workspace suite on an idle machine, five runs each (median, range):
- global test-threads = 8: 22.0 s (21.5-24.9) across 1,668 tests.
- no global test-threads, with a heavy test group (sift-infer, sift-engine, sift-search and sift-sync at
  max-threads = 4): 23.3 s (23.0-28.8) across 1,669 tests, all passed each run.
- after the follow-up (2026-12-21): test kit and sync rig pools cut from 4 to 2 threads, and the heavy group cut
  from the four packages to sift-infer, the engine tests named meaning or syncs, and the sync tests named
  merge_crash or killed (sift-search and the rest of engine and sync run at the default): five runs of
  `cargo nextest run --workspace --locked` at 17.1 s (16.9-17.4) across 1,721 tests, all passed each run; one
  `cargo xtask bar` run green under coverage (18.8 s of tests).

The heavy tests open real ONNX Runtime sessions and real worker programs, and each test kit starts a pool of two
threads; nextest's default 32 test processes therefore oversubscribed threads and real processes when those tests
ran beside each other. Grouping only them caps their concurrency without a global runner limit; the gate refuses
test-threads in the nextest configuration. Running every infer test at default showed one embed test failing on a
denied temp package file under the load, so the whole infer package stays in the group; the engine tests with the
real worker and converter programs and the sync crash and crash-merge loops also stay.

## 15. Model licences

Read at the publisher's page and snapshot on 2026-12-20, one entry per chosen model; the four reading models, chosen
on 2026-12-24 and 25 (section 17), on 2026-12-30, each at the revision its package is made from, which was the
newest of its repository that day.

| Model | Revision | Licence | Converted weights passed on | Notices and attribution | Limits |
|---|---|---|---|---|---|
| MongoDB/voyage-4-nano (embedding) | 587d8d6dcaec029a9779c2098d6af020e4a07c01 | Apache-2.0 | Yes | LICENSE.txt and NOTICE.txt; Copyright (c) 2026 MongoDB, Inc.; builds upon Qwen 3, Copyright (c) 2024-2025 Alibaba Cloud, Apache-2.0 | None beyond Apache-2.0 |
| Horizon-Labs/multilingual-reranker-base (ranking) | c042e782046f935509a3caf6d70867c3d758427c | Apache-2.0 | Yes | LICENSE and NOTICE; Copyright 2026 Horizon Labs; fine-tuned from jhu-clsp/mmBERT-base, MIT, Copyright (c) the mmBERT authors (Johns Hopkins University CLSP), with the MIT notice | None beyond Apache-2.0 and the MIT notice for mmBERT-derived files |
| PaddlePaddle/PaddleOCR-VL-1.8 (reading: tables, charts, formulas) | 7ce6ff8e4aac449e61f6086641912161b09216ae | Apache-2.0 | Yes | The model card names the licence; the repository holds no LICENSE and no NOTICE file, so the package carries the text of the licence and a notice that names the publisher, the revision and what was changed | None beyond Apache-2.0 |
| PaddlePaddle/PP-DocLayoutV4_safetensors (layout) | 129c3f7aa406953441d56d443ac6883733d69f24 | Apache-2.0 | Yes | As for PaddleOCR-VL-1.8; the card names PaddlePaddle/PP-DocLayoutV4 as its base model, under the same licence | None beyond Apache-2.0 |
| PleIAs/Pleias-OCR (lines: its detector and its base recogniser) | 62cdc1b3e666d80e03c27183315808670ab22a9c | MIT | Yes | The model card says "MIT License"; the repository holds no licence file for the model, so the package carries the text of the MIT licence with the publisher named. Its part for sheet music stands under Apache-2.0 with a notice of its own and is not in the package | None beyond the MIT notice |
| lightonai/LightOnOCR-3-1B (describing pictures) | 23d544085c886bbdace647bcfab91203299417e2 | Apache-2.0 | Yes | The model card names the licence; no LICENSE and no NOTICE file, so as for PaddleOCR-VL-1.8 | None beyond Apache-2.0 |

All six allow the project to publish the converted package with the licence and notices beside it; none is gated.

**The same package from Windows and from Linux (2026-12-30).** Packed from the four revisions above, the line
model's package had the same name on both, and the layout model's did not: of the 160,000 numbers of the sine
table that its encoder adds to a page's cells, 1,400 differed in their last bit. The packer had computed that
table, and the logarithms of the places a box may start from, in 32 bits, where the sine, the cosine and the power
of the two systems' libraries round differently. Both are now computed in 64 bits and rounded to 32 once, as the
tables of the other models always were: tried on both systems, the 160,000 numbers, 1.2 million of the other
models' tables and 25,650 logarithms come out alike to the bit. The layout package is
`8c44206b517ab5e16cd768f534a45e21ca58c7eed4e95cd5d10f381ee068dd09` from both now. A test packs a made-up model
with a table of 4,096 cells and holds its name, which the old code missed on both systems, each with another
name. A model added later is
read the same way before it is published; one that does not allow it is reported to the owner with the alternative of
the user's machine fetching the publisher's files and packing them there.

## 16. Vector clusters

Measured in the harness for #205, accuracy and bytes only: no time was taken. The vectors are the 12.4 million
stored codes of the ten-million build (14 segments: five of 2.2 million rows, five of 270,000, four smaller) with
the 174,072 passages of the twelve public sets planted among them, 12,592,195 rows; 3,633 queries; fused nDCG@10
from the harness's word candidates and the engine's fusion rule. The exact scan by codes gives .7173, and .7581
under a filter that passes about 1% of the rows. Today's scan reads 1,635 MB of sign bits per phrasing.

Rows are grouped per segment by hierarchical spherical k-means (fan-out 64) and filed in the nearest cluster. An
entry is the sign bits of a row's difference from its cluster's centre with two correction terms; the best
estimates are scored again by their 8-bit codes. MB read = entries x (code bytes + 8) + rescored rows x 1,024:
what a search needs when each cluster is read exactly and every cluster's centre is held in memory.

| Layout | Entries read | MB read | nDCG@10 | Recall@10 | Recall@200 |
|---|---|---|---|---|---|
| Clusters of 162 rows on average, 128-byte entries, 1,600 rescored | 300,000 | 42 | .7015 | .950 | .918 |
| | 600,000 | 83 | .7092 | .971 | .949 |
| | 1,200,000 | 165 | .7132 | .984 | .971 |
| The same, each row filed in a second cluster too | 600,000 | 83 | .7135 | .986 | .966 |
| | 1,200,000 | 165 | .7157 | .994 | .981 |
| Clusters of 35 rows on average, 128-byte entries, 1,600 rescored | 300,000 | 42 | .7131 | .979 | .956 |
| | 600,000 | 83 | .7158 | .989 | .974 |
| Clusters of 35 rows, 64-byte entries (the first 512 dimensions), 3,200 rescored | 300,000 | 25 | .7130 | .979 | .939 |
| | **600,000** | **47** | **.7157** | **.988** | **.953** |
| The same, and the word search's 50 best scored by their vectors | 150,000 | 14 | .7185 | .974 | .919 |
| | 600,000 | 47 | .7182 | .992 | .955 |
| Rows filed by descending the tree, not in the nearest of all clusters | 600,000 | 47 | .7123 | .976 | .934 |
| The same, and the word search's 50 best scored by their vectors | 600,000 | 47 | .7181 | .985 | .937 |
| Filter of 1%, clusters of 35 rows, 64-byte entries, until 8,000 passing rows were seen | 153,000 | 14 | .7523 | .975 | .935 |
| until 16,000 | **352,000** | **29** | **.7563** | **.989** | **.969** |
| until 16,000, and the word search's 50 best scored by their vectors | 352,000 | 29 | .7582 | .994 | .972 |

- The bars of recall@200 .95 and nDCG within .003 at 50 MB are met by the rows in bold, 35 times fewer bytes
  than the scan, on two conditions that the next two points price.
- **Blocks.** The container checks its sections in blocks of 64 KiB, and a search wants clusters of 2.5 KB. The
  bold rows read 47 and 29 MB when a cluster is read exactly, 55 and 36 MB in blocks of 1 KiB, 86 and 62 MB in
  blocks of 4 KiB, and 368 and 344 MB in blocks of 64 KiB. Built in blocks of 4 KiB, and counted through the
  engine's own files on the 3,000,000 vectors below, each block once a phrasing: 36 MiB (23 of clusters, 13 of
  codes) at 143,000 entries and 90 MiB at 600,000, where blocks of 64 KiB read 274 and 357 MiB. The members in
  blocks of 1 KiB read 33 and 84 MiB: the chosen clusters lie side by side in the file, so finer blocks trim
  only the edges of a run, and a third size was not built.
- **Centres.** One centre per 35 rows is 29 bytes a row as an 8-bit code: 372 MB here, 3.9 GB at 135 million
  passages, against 6 bytes for clusters of 162. Kept on disk instead, behind a coarse level in memory (one
  centre per 313 rows, 3 bytes a row) with each cluster's centre as a 72-byte entry against it, recall@200 falls
  from .953 to .925 and nDCG from .7157 to .7111 at 600,000 entries; with the word search's best scored by
  vector, nDCG stays .7182. A coarse level that reaches twice or four times the budget gives the same: the
  estimate of a centre is the limit, not the reach.
- **Filing.** In every other row a vector lies in the nearest of all its segment's clusters, which costs rows
  times clusters comparisons to build. Filed by descending the tree, which a CPU affords and the engine builds
  first, two points of recall@200 are lost.
- **The engine's own build and probe**, on 3,000,000 of these vectors in three files with 600 queries of three
  sets, against the codes ranked whole: recall@10 .980 and recall@200 .952 at 143,000 entries (the share that
  600,000 is of 12.6 million), .996 and .978 at the budget of 600,000. No lower than the experiment's own
  figure for rows filed by descending the tree. Fused nDCG and the 12.6 million vectors themselves are not
  measured through the engine yet.
- Sign bits compared with the query's own bits rank too poorly inside a cluster. The difference from the centre
  with its correction terms ranks nearly as the codes do [2405.12497]; a random rotation added nothing.
- Half the bits give the same nDCG and cost recall@200 unless twice as many are rescored; a quarter loses .003
  and a fifth of recall@200.
- Smaller clusters serve better than filing a row twice, at equal bytes. Complete segments from 2^13 rows are
  clustered too: scanning the small ones whole cost more and found less.
- Scoring the word search's 50 best by their vectors makes the fused answer as good as the exact scan's at every
  budget: what the words find no longer depends on the probe.
- Owed: every time (a search's 15 ms warm; clustering 2^18, 2^21 and 2^24 rows), k-means in mini-batches with a
  moving average [2611.09501] and clustering on the sign bits alone [2608.14648].

## 17. Reading models

A screen of readers and small pipelines on five sets of page pictures: 30 German pages of six kinds, 70 pages of
the olmOCR tests, 60 pages of OmniDocBench, 30 charts and 14 figures. The scores are this project's own scorer's,
not the public leaderboards'. Speeds were taken one page at a time beside other jobs and are left out: the bar of
ten pages a second is measured apart (#221).

| Reader | Kind | Text tests passed | German character errors | Table cells right | Chart values (with a chart prompt) | Figure points |
|---|---|---|---|---|---|---|
| LightOnOCR-3-1B | reader | 78% | 0.00% | 30% | 17% (44%) | 100% |
| LightOnOCR-3-0.8B | reader | 77% | 0.01% | 32% | 16% (48%) | 91% |
| Xiaomi-OCR-0 | reader | 76% | 1.64% | 40% | 12% | 0% |
| GLM-OCR | reader | 72% | 1.51% | 22% | 14% | 0% |
| Pleias-OCR | pipeline, 28 M, MIT | 71% | 0.03% | 54% | 20% | 9% |
| OvisOCR3 | reader | 70% | 0.00% | 46% | 8% (40%) | 0% |
| Indra default | pipeline, restricted licence | 63% | 0.04% | 75% | 24% | 48% |
| Myna | pipeline, 11 M | 59% | 0.59% | 46% | 24% | 93% |
| Nemotron-3.5-Parse | reader, 0.63 B | 59% | 0.50% | 40% | 53% | 100% |
| Indra tiny | pipeline, 1 MB | 40% | 0.58% | 70% | 25% | 28% |
| PaddleOCR-VL-1.8 behind its layout model | pipeline with a reader | not run | 0.05% | 92% | 8% (58%) | not run |
| Uzhi-OCR-Prism-3.2 | layout, then crops | not run | 0.43% | 79% | 9% | not run |

- Clean German is read by nearly all of them. The best text comes from the LightOnOCR-3 readers, the best tables
  and charts from PaddleOCR-VL behind its layout model; the best small pipeline under a plain licence is
  Pleias-OCR.
- Left out by licence: HunyuanOCR (its licence excludes the EU), Indra default and Surya (revenue limits).
  Thirteen more readers were run and lie below these.
- **Chosen for the speed run (owner, 2026-12-24):** Pleias-OCR as the fast part for every page, PaddleOCR-VL-1.8
  behind its layout model and LightOnOCR-3-0.8B as the readers for tables, charts, figures and hard pages. Whether
  a fast pipeline with one reader serves, or the reader's own pipeline alone, is decided by their speed alone on
  the GPU.
- **Their networks on the GPU** (2026-12-24, TensorRT in half precision, each network at its best batch, timed in a
  fresh process; networks only, without drawing a page or cutting out its lines). The fast pipeline needs 7.9 ms
  for a page of 60 lines, 127 pages a second: finding the text 1.4 ms, the lines 1.7 ms, reading the text 3.2 ms
  (18,971 lines a second at a line 1,024 wide), the reading order 1.4 ms. PaddleOCR-VL-1.8 behind its layout model
  (1.7 ms a page): its picture side takes 138 regions a second whatever the batch, and it writes about 8,000 tokens
  a second from 32 places up, so a table of 300 tokens costs about 46 ms, a page whose 13 regions all go through
  it 260 ms (3.8 pages a second), and a page of text with two such regions about 100 ms. LightOnOCR-3-0.8B wrote
  1,089 tokens a second at 64 places, about 0.9 whole pages a second. So ten pages a second are reached where the
  fast pipeline reads the text and a reader gets only the regions that need it. Not measured yet: the processor's
  share of a page and the pipeline end to end.
- **What a page costs end to end on the GPU** (2026-12-25, from clean timings). The layout network over the 70
  public sample pages of seven hard kinds finds 0.39 tables, 0.06 charts, 0.51 pictures and 1.5 shown formulas a
  page; 53% of the pages hold no table, chart or picture. In its saved answers on public pages the reader writes
  418 tokens for a table on average (median 199, nine in ten below 1,136) and 823 for a chart asked for its
  values. Its writing slows with the tokens a region holds: with 32 regions at once a step takes 4.2 ms at 256
  held tokens and 15.3 ms at 1,024, so the 8,000 tokens a second above hold for short answers only. A decoder
  that hands back only the new part of its caches, kept in half precision, takes 3.3 and 12.3 ms and holds 2.4 GB
  in place of 5.4; the rest of the growth lies inside the exported graph. With that decoder a table costs 126 ms
  on average (median 31) and a chart 231 ms, and with tables and charts sent to the reader and formulas read by
  the pipeline's own maths network the sample as a whole comes to an estimated 14 pages a second: old scans 45,
  many columns 22, headers and footers 6, pages of tables 5. Joining more of the small networks into one graph
  saves little, since one call costs 0.1 to 1.4 ms at batch one and the whole fast pipeline is 8% of the 100 ms
  that ten pages a second allow: the reader's writing decides the speed. PaddleOCR-VL does not describe pictures
  (0 of the figure points); LightOnOCR-3-0.8B does, at about 0.1 s a picture as measured so far.
- **What a size of engine holds** (2026-12-25; what the process held less the 0.4 GB a process holds by itself).
  The detector at 8 pages 0.5 GB, at 32 pages 1.9 GB, at the same 1,970 pages a second; the recogniser at 128
  lines 0.8 GB and 27,600 lines a second at a line 1,024 wide, faster than the engine sized for 256 lines above;
  the layout network at 4 pages 0.5 GB and 561 pages a second, at 16 pages 2.5 GB and 511, at 64 pages 6.7 GB;
  the reader's picture side at 8 regions 1.3 GB and 159 regions a second; its decoder at 32 regions 5.0 GB as
  exported and 2.0 GB with the half-precision caches. So the reading networks need about 5 GB together at the
  smallest sizes that keep their speed, where the generous sizes of the first run held 20 GB.
- **The reader's decoder in a form of sift's own** (2026-12-25, quiet GPU, half precision; a step writes one token
  for every region in flight). Profiled layer by layer, a step is some 460 operations of about 8 µs each and the
  reading of weights and caches: nothing computes for long, so the number of operations and the bytes of cache
  that move decide its speed. The exported graph repeated each layer's keys and values for every query head (two
  key-value heads serve sixteen), which copies eight times the cache at every step; it handed the caches back
  whole and turned the keys before each product. Written with the query heads of a group folded into positions,
  the caches in three blocks (an old one that is only read, a recent one of 64 tokens into which a step writes
  its token, and the call's own tokens), token ids going in and the chosen id coming out, a step takes 2.9 ms at
  256 held tokens and 4.0 ms at 1,024 with 64 regions in flight, and 3.9 and 5.8 ms with 128 (the engine alone,
  from TensorRT's own builder), where the exported graph took 4.2 and 15.3 ms with 32. The recent block joins the
  old one every 64 steps, in 1.5 ms for 32 regions of 1,024 tokens. One graph serves the prompt and the steps: a
  prompt of 512 tokens for 32 regions takes 95 ms. Through ONNX Runtime, with every cache bound on the GPU, a
  whole loop (a prompt of 185 tokens, 600 tokens written, nine joins; the middle of three rounds) writes 5,200
  tokens a second with 32 regions in flight, 9,800 with 64 and 13,800 with 128; the runtime adds about 1 ms a
  step for the 150 tensors it binds. An average table of 418 tokens thus costs about 43 ms with 64 regions in
  flight, where it cost 126 ms. Each form was checked token for token against the published model on three
  regions: 96 of 96 on the CPU and, in full precision, on the GPU with its joins; in half precision, in a graph
  that takes no care for it, 91 of 96. Tried and dropped: one cache of fixed size that each step rewrites (3.5 ms
  with 32 regions: the rewriting is half the step); every layer's cache stacked into one tensor (4.8 ms with 64:
  TensorRT copies each slice); and TensorRT's own layers for transformers (10.16): its fused attention does not
  build with a mask where query heads and key-value heads differ in number, and copies the cache before it reads
  it (5.0 ms with 64 regions of 1,024 tokens), and its write into a cache in place, 5 µs by itself, makes every
  reader of that cache take a copy.
- **The same decoder as the packer writes it** (2026-12-25). Written node by node in the operators the packer
  uses, in half precision with the packer's care (the stream of states divided by 64, each norm and the
  attention's softmax computed in single precision), the decoder gives the published model's tokens on the three
  regions, 96 of 96, through an engine built with strict types and loaded as sift loads its engines. ONNX
  Runtime's own TensorRT build, which does not keep a graph's types, gives 82 of 96: an engine for the reader is
  built by TensorRT's builder, as the others are. On that route a whole loop writes 12,700 to 13,800 tokens a
  second with 64 regions in flight and 18,300 to 18,800 with 128, for about six seconds; then the graphics driver
  of the reference machine halves the GPU's clock under this load (2,565 to about 1,320 MHz, 230 W to 130 W, no
  throttle reason shown) and the loop writes 10,100 to 10,600 and 15,100 tokens a second. Pinning the program to
  the fast or the slow cores, a high priority and buffers made once change nothing in that. The driver's power mode set to
  maximum performance for the program alone changes nothing in that, while TensorRT's own timing program, which
  leaves no gap between launches, keeps 2,730 MHz and 240 W for the same engine: the drop goes with the gaps the
  runtime leaves between a loop's launches. Open: whether the other networks of a sync fill those gaps, and
  whether earlier measurements on the GPU ran at the lower clock. In the gate the packer's own graphs are held against a
  second decoder written in plain code for a tiny model: the same words for rows of different lengths, with a
  picture among the tokens, across joins and for every size of the recent block; in half precision the same
  words until two of them all but tie. Not measured yet: the packer's graph of the published model on the GPU,
  the second reader in this form, and regions of mixed lengths.
- **The packer's graphs of the published model** (2026-12-25). The published reader, packed by sift's packer
  and run through ONNX Runtime on the processor in single precision, against the original model on three regions:
  the picture side gives the original's features for pictures of 588, 688 and 4,880 patches in one batch
  (largest difference 0.0002 at values up to 10), and the decoder the original's own choice at each of 96
  steps, given the original's tokens, across three joins of the recent block. The picture side takes a
  picture's patches block by block, so that the four patches of a token lie side by side and nothing is
  gathered; where a patch lies on the position grid is worked out beside the graph. Not measured yet: these
  graphs in half precision on the GPU.
- **A region read on the processor by sift's own code** (2026-12-25). From a picture to its text without the
  original's code: the picture is brought to the size the published rule gives and resampled (the same bytes as
  Pillow's on three real regions of 0.3 to 2.9 million bytes), cut into patches, seen by the picture side, put
  into the prompt and decoded across joins, and the tokens are turned into text. Three regions of pages of a
  public benchmark, read in one batch with up to 48 tokens each, come out to the letter as the text the
  original model writes for them. The original was run with its fast preprocessor, which resamples with another
  library; the text was the same.
- **The reader as a package** (2026-12-25). The worker program's pack command writes the published reader
  into one package named by its contents: the graphs of both precisions with their weights, the tokenizer, and
  a reference of sixteen tokens that the reader writes for a picture drawn by a fixed rule. For the published
  model that is 5.1 GB, written in under four minutes on the processor; the command opens the package again
  by its contents and reads the reference anew before it reports it.
- **The reader's engines** (2026-12-25, measured on the reference GPU, three repeats each). The runtime serves
  only the first shape profile of a prepared engine, so each use of a graph is an engine of its own. An engine
  keeps working memory for the largest corner of its box, about 111 bytes for each row, token and held place of
  the decoder: a box for 64 rows of one token over 5,440 held takes 0.2 GB, one for prompts of 4 rows of 1,344
  tokens 0.8 GB, and a single box for prompt and step would take tens of gigabytes. A prompt costs by its tokens
  and not by its rows: 64 rows of 180 tokens take 61 to 81 ms in one call and the same in four calls of 16;
  4 rows of 1,233 tokens take 65 ms and one row 17 ms. Steps want many rows: a step of 64 rows takes 4 to 5 ms
  over 300 held and 12 ms over 1,500, a step of 4 rows 4.6 ms. The picture side gains nothing beyond four
  pictures at once: 3.7 ms for a small picture, 52 ms for one of the most pixels. From that, a reader has five
  engines: the picture side for 4 pictures, the prompt for 1, 2, 4 or 8 rows (8 unless less memory is wanted),
  the step and the join for 64 rows, and a small graph that stacks the rows of several prompt calls. A batch is
  prompted a few rows at a time, stacked on the GPU and then written all together; in the gate that path writes
  what a prompt taken whole writes. The five engines of the published model are built in a minute and a half
  and are 2.6 GB.
- **The reader on the GPU** (2026-12-25, by hand). On its engines the reader writes its reference's sixteen
  tokens with the shares of each within 0.011 (half precision against single), and the three real regions
  token for token as the original model writes them. A load checks that: the share of every token must lie
  within 0.03 of the reference's, and the comparison ends where a token differs, since two all but equal tokens
  may change places between machines. The whole reader, with the work on the processor: 64 small regions in
  0.90 s, of which 0.24 s prepare the pictures on the processor, 0.26 s are the picture side, 0.15 s the prompt
  and 0.20 s the 49 steps; 16 regions of the most pixels in 5.4 s, of which 3.1 s prepare the pictures, 1.4 s
  are the picture side, 0.5 s the prompt and 0.3 s the 65 steps. That was with the pictures prepared on one
  thread; the cost there is the resampling, 0.19 s for a region cut from a picture of 14 million pixels. With
  the regions of a batch shared out over the processor's threads the same batches take 0.77 s and 2.6 s. In
  the later part of a run the GPU's clock stands at about half, for which the driver names idling as its
  reason although the GPU is busy; the picture side then takes 87 ms for a picture of the most pixels,
  against 52 ms alone. That is not explained yet. Keeping every value of a step on the GPU does not change it:
  a step of 64 rows goes from 3.8 ms to 4.8 ms after about six seconds of the loop. The runtime's replay of
  recorded GPU work holds the full clock at 2.8 ms a step, but it is right only while every shape and every
  place in memory stays as it was recorded, and the reader's shapes change with each step: it is not used.
- **Seats that are filled again** (2026-12-25, by hand; rough, other builds ran beside it). A batch that runs
  until its longest region ends leaves most rows idle: on three public pages (82 regions, 5,916 words) 15 to 41%
  of the 64 rows were at work, and the steps were two thirds of the time. Now a region that has ended gives its
  seat to the next one waiting, of whatever page, each time the newest words are joined to the older ones (every
  16 steps); a simulation over a stream of 300 pages keeps 88% of the seats busy that way, 96% with a refill at
  every step and 67% at every 64. Measured on a stream of 24 pages, every word through the reader: 0.9 pages a
  second against 0.28 before, the same text in both rounds, and the GPU's memory level at 16.5 GB. The join
  became two engines, so that a reader has six. A fold puts zeros in front, cuts the columns no row needs any
  more on the left and appends the newest words; a seat writes the fresh prompts over the rows that ended. One
  graph of both either reserved 7.6 GB of working memory for its largest shape or, written straight to its
  output, gave wrong values for the rows it was to keep under TensorRT 10.16 (for one of the two layouts of the
  caches, from a length of 40 on; the same file is exact on the processor, and no builder setting changed it).
  Each of the two engines agrees with a plain computation to the last bit at three sizes; the fold reserves
  0.2 GB, the seat nothing.
- **What a load proves** (2026-12-25). The reference region is read twice at every load and at packing, the
  second time seated beside the first while that still writes, and the two readings must agree: so a fold and a
  seat that keep rows are proven on the user's own GPU, where one region read alone proved neither. A seat graph
  written by hand that zeroes the rows it keeps is refused at the very word where the damage begins. A word that
  differs from the reference passes only where both readings held less than 0.53 of it; before, any other word
  passed whose share was near the reference's. On the real engines the reader passes the doubled check and reads
  the three public pages as before.
- **The line networks on engines** (2026-12-25, by hand; rough, other builds ran beside it). `sift-model engine`
  builds the two engines of a line package in under a minute: the published graphs as they are, in 32 bits, the
  detector for sheets from 32 to 2,560 pixels a side, the recogniser for 1 to 64 strips up to 8,192 pixels wide.
  A sheet takes 1 to 2 ms on the GPU and sixteen strips of 512 pixels as long; the recogniser's engine reserves
  770 MiB. Through the engine, 48 scanned pages that differ come back in 28 s with the start of the worker, where
  three take 12 s: about three pages a second, against 0.9 with every word through the reader. One of the three
  public pages, a dictionary in small print, loses words to the line recogniser that the reader had right: the
  count belongs to #224.
- **The layout network as a package** (2026-12-25). The model that finds a page's regions (a backbone of
  convolutions, an encoder over three scales, a decoder of six layers that samples those scales, two heads
  for the reading order and one for the page's turn and warp) is written by the packer part by part from the
  published weights, with no export in between. On three pages its graph agrees with the original code at the
  level of rounding: class scores within 0.0006 at values up to 13, boxes within 0.00004 of the page's side,
  the order scores within 0.004 at values up to 71. In half precision, on the GPU, the 300 candidates come in
  another order, so what is kept is compared: the same 15, 57 and 5 boxes as the original keeps, each within
  0.0011 of the page's side and 0.011 in its score, in the same reading order. The graph takes a page as bytes
  and divides by 255 itself. The package holds both precisions (135 MB and 68 MB of weights) and a reference:
  the best eight candidates on a page drawn by a fixed rule, lines of ink above a grey figure, where the
  published model names an image at the figure's place with a score of 0.73. A load is held to it by what is
  found and not by its order: every recorded candidate needs one of its kind within 0.01 of the page's side
  and 0.05 in its score. Packing the published model takes four seconds on the processor. In the gate a small
  model of the same build is held against a second implementation in plain code, in both precisions, and on a
  page wide enough that the cells at its border are no place to start a box from.
- **A page through both models** (2026-12-25). Before the layout network a page is stretched to the network's
  square as the original does it, with four taps and no smoothing: against the original's bytes one of three
  pages is identical and the other two differ in under 100 of 1.9 million bytes, by one; that takes 25 ms a
  page on one thread, whatever the page's size. After it, what is kept is ordered as the original orders it: on
  the three pages the same 15, 63 and 5 regions, each of the same kind and at the same place in the reading
  order, in 0.05 ms a page. The layout network's engine, built by hand, takes 4.3 ms for one page and 1.9 ms a
  page from eight at once, 535 pages a second; nothing is gained beyond eight. The worker program, given the
  reader's package and the layout model's, serves pages through both: the regions of every waiting page are
  found in one batch and read in their order, a table, a chart and a formula each with its own prompt, while
  pictures wait for the describing model. That runs on the processor so far.
- **A page's text by its lines** (2026-12-25). The fast part chosen for every page is two small networks of
  Pleias-OCR (MIT, 28 M parameters in all its parts): a detector of 0.9 MB that marks where lines run, and a
  recogniser of 11 MB for Latin, Cyrillic and Greek that reads one line. Their package holds the published graphs
  byte for byte, beside the letters and a reference: the word that the networks read of a line which sift draws by
  a fixed rule. What lies between the networks is sift's own code. Against the original on 24 readings of 23
  public pages: the boxes of all 3,966 lines are equal; the strips cut for the recogniser are at most one tone
  off, one of 3,970 a pixel wider; from the original's own answers all 3,970 lines come out to the letter; and the
  original's recogniser reads 3,968 of the 3,970 strips as it reads its own. The lines are then given to the
  regions of the layout model, in rows and columns, and the page is written as Markdown: headings by the level of
  their number, tables as rows of cells (as HTML only where cells are merged), formulas between dollar signs, a
  picture as its place alone, and the headers and footers set apart by the two signs that let a header that
  repeats stand once in its document. What is no running text (tables, charts, formulas that stand alone) still
  goes to the reader. In the worker, the networks run on the processor so far; how fast is not measured.
- **What held the pace of text pages** (2026-12-25). On a page of 230 lines sift's own steps around the two networks
  take 82 ms on one core. The rest was the recogniser's answer: 2,595 numbers for each frame, one a sign, so 737 MB
  for that page, brought back from the GPU and searched by one core, which takes 490 ms by itself. The packer now
  adds three nodes to the published graph, which is kept in it node for node: the graph says for each frame which
  sign is the surest and how sure, and gives nothing else. On 594,023 frames of 23 pages and a darkened copy of one
  no sign differs, the shares agree within 0.00002, and the answers take 7 MB instead of 6,166. How much faster a
  page is on a GPU is to be measured.
- **Sift's own steps on a page** (2026-12-25), on the same 24 pictures, each step the best of five runs, with other
  work on the machine and 32 threads allowed; every value is the same to the bit before and after. Scaling a page
  for the layout network takes 4.5 ms instead of 24: each row of the page is read once by a thread, and not once for
  every row that needs it. The strips of a page of 230 lines take 7 to 10 ms instead of 52, the two sheets for its
  detector 5 instead of 13. A thread more is taken for every 16 lines, 128 rows of a sheet and 100 rows of the scaled
  page, and never more than the runtime has threads. A path of its own for strips that lie level brought no more than
  a shorter form of the usual one and was left out. Of 109 ms on that page some 45 are left, the largest part the
  numbers for the recogniser. The strips of several pages in one batch of the recogniser would save little: 322 runs
  for the 24 pictures one by one, 300 with four together, since the batches are full already.
- **The describer's package** (2026-12-25). `sift-model pack` makes a package of the kind `describing` from the
  published folder of LightOnOCR-3-1B, the model chosen for charts, figures and hard pages. Its decoder is written
  by the reader's own writer, which now also knows norms on queries and keys and a head that is the table of
  words; so the seats, the folds and the engines' signals of the reader serve it unchanged. Its picture side is
  written anew: the layers are shared with the reader's, the places, the colours' mean and spread and the merging
  of four patches are its own. A picture is shrunk only where its longer edge is over 1,540 pixels and never
  enlarged, so the longest prompt holds 3,095 tokens. Both sides agree with a plain calculation of the same model
  in tiny, in 32 and in 16 bits. With the published weights, on the processor, on three figures cut from public
  pages, the package writes the words of the graphs that were exported from the original: in 32 bits all 240
  compared, in 16 bits all 144 of two of the figures, each as sure as there within 0.004.
  In 16 bits its picture side holds the stream between the layers divided by 64, as the decoder does: on whole
  figures the stream reaches 207,000, where 16 bits end at 65,504. A processor hides that, since it reckons in 32
  bits inside; the first run on a GPU showed it, and giving out every inner value found the place. On six pictures
  the largest value in either graph is now 8,256.
  Nothing calls it yet but the packer, which proves a package by fifteen short words that sift
  draws and the model reads, up to its own end after 52 tokens; they are placed so that no token is near a tie; how
  fast it is, and how many pictures fit a GPU side by side, is not measured.
- **What the describer writes, and what of it stands in a page** (2026-12-25). It is asked with the one word of its
  published prompt, `grounding`. On the same 14 made-up figures the empty prompt gives names of files that do not
  exist, pieces of HTML and lists of rough values, where the word gives a sentence for a picture and a table of the
  values for a chart. What it writes is blocks, each led by a label and a box: in 44 answers (30 public pages with
  charts and the 14 figures) every block begins so and no label is unknown. The page keeps the words and drops
  labels and boxes: a picture becomes `![what it shows]()`, a chart's table rows of cells (HTML only where cells are
  merged), a title a plain line, since a figure's title heads no part of the document, and a page's number goes. Of
  the 44 answers no word was lost, and the text is little more than half as long.
- **Both reading models on their engines in the worker** (2026-12-25). The engine command builds the layout
  network's engine as it builds the reader's five: one engine for one to eight pages, in 91 s, 74 MB. Given
  `--device tensorrt`, the worker takes for each model the first set of engines under its package that opens,
  holds both to their reference checks and reads pages through them: ready after 9 s, and three pages of a
  public set come back whole with the same text in every round, a chart as the table of its points and the
  formulas as LaTeX. Three pages take 11 s so far, where the bar asks for ten a second: the parts are not timed
  yet, and that is the next measurement. A fault that no test of the gate can see was found in that run: the
  reader let go of its sessions before the values that live in their memory on the GPU, and the worker died at
  its end; the values now go first.
- **Through the engine on the GPU (2026-12-26, a quiet machine, three rounds, each in a fresh home).** The reading
  worker with its four models is ready about 19 seconds after its start and holds 22.8 to 24.1 GB of the GPU's
  memory. Sixteen pages of a kind, drawn from a PDF, read and stored, by the time of the sync that waits for them:

  | Page kind | Seconds for sixteen pages | Pages a second (median) |
  |---|---|---|
  | plain text, 25 lines | 0.79, 0.79, 0.84 | 20.2 |
  | small print, about 290 lines | 3.47, 3.59, 3.38 | 4.6 |
  | maths, four display formulas and a chart | 4.51, 4.43, 4.92 | 3.6 |

  One run each on the evening before, with the machine a third busy: 12.7, 3.2 and 2.8 after the line model chose
  its letters inside its graph, 5.5, 1.05 and 2.8 before it; the page's own steps on several threads came
  between the two measurements. The small print is bounded by the recogniser's runs, about 300 a page, the maths
  page by the reading model's steps for its formulas. The describing model passes its doubled load check on
  TensorRT in half precision and wrote of a drawing what it shows; `sift reader` built the line model's two
  engines in 71 seconds.
- **Where a page's time goes (2026-12-26, the worker alone on raw pictures, eight pages in flight).** The worker
  reads 27 plain pages a second, 4.7 of small print and 4.1 of maths, so drawing the PDF, the engine and storing
  add little. In milliseconds a page: a plain page takes 40 (layout 13, lines 23). Small print takes 214: layout
  11, lines 108, of which the recogniser's 39 runs take 66, and 88 for its one picture, which the describing
  model describes alone in 14 steps of 6.2 ms. A maths page takes 256: layout 12, lines 22, and 214 in the
  reading model for five regions (sight 58, prompts and seating 27, 26 steps of 4.7 ms). A step costs the same
  with one seat busy as with all, and pages come in one by one, so most seats stay empty: with 32 places in the
  worker in place of 8, maths pages rose from 4.1 to 5.9 a second in a trial. A page's own steps and the models'
  turns take turns on one thread, and on small print the GPU is busy less than half of the time (#224).
- **What the reading folder holds of the GPU's memory (2026-12-26).** With engines for 64 seats and for runs of
  64 lines the worker held 12.0 GB with the reading model and the layout network, 16.2 GB with the line model
  and all 24 GB of the card with the describing model. A page with a table and pictures then failed for want of
  memory, and with the embedding model set as well, sixteen maths pages took 30 seconds instead of 4.5. The
  weights are 5.8 GB; the rest is what the engines reserve: the recogniser 3.2 GB for 64 lines of 8,192 dots
  where a run holds 8,192 dots in all, the reading model's 64 seats 5.9 GB, the two prompts 2.2 and 2.0 GB, the
  describing model's step 1.8 GB, the layout network 1.1 GB, the detector 0.9 GB. With runs of 16 lines the
  recogniser reserves 0.8 GB and the three kinds are read as fast; on 19 public pages its engine finds 1,353 of
  the original pipeline's 1,410 lines whole where the engine for 64 found 1,359, and how the lines of a page are
  grouped into runs changed no letter on these 19 pages. On 70 different pages it does on 12 to 16, since a line's
  text depends on the width its run is padded to (section 35); so a page's lines run by themselves, and the six
  lines may come from the widths of the runs as well as from the two builds. With 16 seats the
  worker holds at most 19.3 GB on maths pages and 21.0 GB on the page that failed, which is read; maths pages
  run at 3.7 a second instead of 4.1. Measured with every seat full of the largest picture, the describing
  model held 17.2 GB with four seats and wrote 104 tokens a second, and holds 11.1 GB with two at 95: a step
  of four such seats costs twice a step of two. These three sizes are the engines' now, and `sift reader`
  measures the two large models, so that the embedding model comes up with 4 rows beside them and sixteen
  maths pages are read and embedded in 5.8 seconds. A measurement of the layout and the line model, and sets
  for other cards, are owed (#566).
- **Pages through the engine since the models moved to the agent (2026-12-30, v4 at `4ec9eb36`, release
  builds, the card at its clock, the reading folder alone in the home, every model loaded by the same pages
  before; sixteen pages a kind, a sync that waited for its pages).** Plain text 13.9 pages a second, small print 3.3,
  maths 2.2, where the worker of 2026-12-26 gave 20.2, 4.6 and 3.6. The first time a run needs a model it also
  waits for its load: the same small print took 10.8 s instead of 4.9 s, the maths pages 6.6 s to 7.1 s. Time
  marks along a page's path (a copy that was never committed) say where it goes. *Plain:* a page is looked at
  in a call of its own; the worker computes for 40 ms (layout 15, lines 26) and then waits 18 ms for the next
  picture, since the agent hands a device its next call only when the one before is answered and a picture of
  several megabytes travels from the engine through the agent to the worker meanwhile. *Small print:* the lines
  take 143 ms a page, half of the run, and the 18 turns of the describing model another 38%; one device does one
  thing at a time, so the two add up. *Maths:* 85% of the run is the reading model's turns, 56 of 100 ms each,
  with 8 regions seated and 5 more waiting on average.
- **The reading model seats its engine's 16 rows again (2026-12-30).** Since the models moved to the agent a
  decoder had seated as many regions as its form's size says, which for an engine is the rows of its prompt (8),
  not the rows it decodes (16). Seating by the engine's own rows, with the agent handing regions ahead by the
  seats a worker tells, brings maths pages from 2.2 a second (2.15 to 2.44 in six runs) to 3.0 (2.54 to 3.14 in
  six) for 0.8 GB more of the card; plain pages and small print stay as they were. What is left to the 3.7 of
  the old worker, and the plain pages' wait for their pictures, is #224's.

## 18. A socket connected under a deadline on Windows

Measured on the developer's machine on 2026-12-28, under load.

- On Windows a socket connected under a deadline (`TcpStream::connect_timeout`) does not know at once that it is
  connected. A copy of it made in that moment refuses to be shut down for good ("not connected"), so a hang-up
  through the copy does nothing and the other side never sees the end.
- A test of one dial hung in 8 of 4,000 runs and in 7 of 6,000, each time with that error from the shutdown. A test
  of 32 diallers with 8 dials each, each connection shut through a copy, failed in 19 of 20 runs.
- What followed: the dialler asks a socket for its peer before it hands it out (`SystemNetwork::connect`). The first
  test then hung in 0 of 6,000 runs, and the second passed 20 of 20. It is the stress test in
  `crates/reach/tests/suite/shutting.rs`.

## 19. A first sync after the models moved to the agent

Measured on the reference machine on 2026-12-28, quiet, with release builds: a first sync of 88,084 abstracts
(100,394 passages) on the engine of 32 rows, timed from the command to its end, the build before the agent and the
build with it in turn.

- **Before the mends** the build with the agent took 208.3 s where the build before it took 56.2 s, with the GPU
  35% busy. Three things came together. The model also lay on the processor: with the first few rows waiting, the
  planner takes the device that is ready soonest, and the first guess of a card's load was 22 s against 9 s for the
  processor; a second later it put the model on the card too, and nothing took the copy on the processor away
  again. An engine sent two calls ahead in all, of which one then lay on the processor for seconds. And a call
  holds as many rows as the smallest loaded form admits, 8 on the processor against 32 on the card.
- **What followed.** The processor no longer serves a model that a card holds: its place falls out of every plan
  in which a card has the model loaded or is loading it, and its copy leaves once the card's lies loaded. An engine sends two calls ahead for
  each device the model is loaded on, and it is told a model's facts anew when a copy has left. With the calls
  alone the sync took 92.6 s, with the copy gone but the facts not told anew 103.3 s.
- A first rule, by which a copy left that did less of its model's work than the planner's margin, was measured at
  56.6, 57.6 and 57.1 s and then replaced before it landed: read through, it could put out the faster copy of an
  idle model, and it loaded and unloaded a copy as the margin moved.
- **After the mends** the sync took 57.2, 57.6 and 56.8 s with the agent and 56.9, 56.8 and 56.7 s before it, the
  GPU above 90% busy in both and 5.4 GB of it in use. The model is still loaded on the processor once, in the
  first seconds of an agent's first sync, and leaves when it has landed.
- Not measured: a machine with two cards, and a card that another program fills.

## 20. Where the time of a question's encoding goes

Measured on the reference machine on 2026-12-29, quiet, with release builds of v4 at `4a5e0d53` that wrote ten time
marks along the path of a question (a copy that was never committed), the embedding model as its engine of 32 rows on
the card; questions of 3, 12 and 60 words through the HTTP door, 200 of each after 20 to warm up, medians (#490).

- **The path outside the model** takes 0.3 to 0.6 ms together in every state measured: the tokens 0.04 to 0.09 ms,
  the engine until the call is written 0.004 ms, the way to the agent 0.07 to 0.08 ms, the agent 0.02 to 0.03 ms,
  the way to the worker 0.04 to 0.05 ms, and the answer's way back 0.13 to 0.16 ms. Nothing on it waits or copies
  in a way that matters, and nothing was changed.
- **The model's run depends on the card's power saving.** With the driver's power saving on, a card at rest falls
  to its lowest power state (a clock of 210 MHz, 7 W), and the same question of 12 words takes 3.1 ms in the model's
  run when questions follow each other, 11.9 ms after 20 ms of rest, 35.8 ms after 0.1 s, 44.5 ms after 0.5 s and
  43.2 ms after 2 s. With the driver set to hold the card at its clock (2,565 MHz and about 50 W at rest, in force
  only after a restart of the machine) it takes 3.0 to 3.3 ms after every pause, and questions of 3, 12 and 60
  words take 3.2, 3.2 and 3.4 ms to encode.
- So the flat 34 ms that the step times of 2026-12-23 showed for every length of question were a rested card under
  the driver's power saving, met by questions asked one a second. Holding the card at its clock is a person's
  choice in the driver: about 43 W at rest on this machine for 40 ms a question.
- Not measured: the processor, and a card without an engine built for it, on which the model has no form and goes
  to the processor.

## 21. An engine and its agent as two instances on one machine

Measured on the reference machine on 2026-12-29, quiet, with release builds of v4 at `4a5e0d53`: an engine with a
home of its own and no runtime, every call of it going to an agent in another folder that listens on the loopback
address behind TLS 1.3 and holds the embedding model on the card; a first sync of 88,084 abstracts (100,394
passages), timed from the command to its end (#280).

- **Through the link** the sync took 70.9 and 72.9 s; with the engine's own agent, in turn with them, 73.9 and
  69.7 s, and 70.9, 71.4 and 71.9 s in three more runs. The link costs nothing that these runs can tell.
- **The agent ended during a sync**, 25 s in, when 31,236 passages were encoded, and was started again 37 s later.
  At its end the agent said which model it held on which device, that an engine was joined and that two calls were
  cut off. The sync waited, and `status` said that the agent at that address does not answer and is tried again
  10 s after each try, with the reason of the last try. With the agent back the sync encoded the rest and ended
  after 116.0 s with all 100,394 passages encoded and one restart counted.
- **The card's power saving** was on in all of these runs (a driver update had put it back), which is why they took
  about 71 s where the same sync takes 57 s (19). The driver named the card idle while sift kept it 95% busy and
  ran it at 1,455 to 2,175 MHz and about 280 W. The programs are not the cause: the build from before the day's
  changes took 72.4 and 73.3 s in turn with the current one at 70.9 and 71.4 s; a sync with time marks spent 97%
  of the worker's time in the model's run, 11.7 ms a call, and a quarter of a millisecond between two calls;
  engines of 64 rows instead of 32 took 66.9 and 73.0 s; the worker ran on the fast cores at normal priority, and
  the desktop took 6% of the card. With the power saving off and the machine restarted, the card ran the same sync
  at 2,588 MHz and 444 W in 60.3 s under the same sampling.
- Not measured: two machines, and an engine in WSL with its agent on Windows.

## 22. Four sizes, and what they say of the reference size

Measured on the reference machine on 2026-12-29 and 30, quiet, with release builds of v4 at `4a5e0d53`, the embedding
model as its engine of 32 rows on the card and the card held at its clock (20). Public abstracts, each smaller set a
prefix of the next, a fresh home for each size: a first sync watched once a second from outside; a sync with nothing
changed; a sync after one document in a thousand was changed in place; then the home opened anew and 1,000 public
questions of the twelve evaluation sets asked through the HTTP door twice, `size` 4000 (#584, with #347 and #452).

| | 10 thousand | 100 thousand | 1 million | 12.4 million |
|---|---|---|---|---|
| Documents | 9,400 | 83,873 | 866,720 | 11,638,421 |
| Passages | 9,992 | 89,679 | 926,269 | 12,418,309 |
| **A first sync** | 8.2 s | 58.0 s | 562 s | 6,953 s |
| every passage found by words after | under 1 s | 3.0 s | 12.4 s | 284 s |
| passages encoded a second, steady | | 1,592 | 1,683 | 1,773 |
| from the last encoded passage to its end | 1 s | 1 s | 1 s | 1 s |
| the engine's memory, median / largest | 0.29 / 0.37 GiB | 0.53 / 0.67 GiB | 0.80 / 1.96 GiB | 2.07 / 3.69 GiB |
| all of sift's processes together, largest | 1.20 GiB | 1.13 GiB | 2.40 GiB | 4.15 GiB |
| live segments, most / at the end | 1 / 1 | 3 / 3 | 28 / 7 | 57 / 14 |
| `status` asked every second, median / largest | 11 / 43 ms | 5 / 22 ms | 6 / 68 ms | 9 / 130 ms |
| **The store** | 29 MB | 278 MB | 2.88 GB | 37.6 GB |
| words / texts / vectors / catalog | 8 / 9 / 11 / 1 MB | 74 / 93 / 101 / 10 MB | 0.74 / 0.98 / 1.05 / 0.11 GB | 9.4 / 12.7 / 14.1 / 1.4 GB |
| **A sync with nothing changed** | 30 ms | 32 ms | 261 ms | 3.5 s |
| **A sync after one document in a thousand changed** | 1.1 s (5) | 1.3 s (79) | 2.5 s (887) | 18.5 s (11,767) |
| **The home opened anew:** the door after | 204 ms | 207 ms | 207 ms | 204 ms |
| `status`, the first / the next | 168 / 13 ms | 225 / 2 ms | 236 / 23 ms | 305 / 39 ms |
| the engine's memory after the 2,000 questions | 0.21 GiB | 0.34 GiB | 1.08 GiB | 1.80 GiB |
| **A search,** median / p95 / largest | 16.0 / 33.0 / 52.0 ms | 20.6 / 35.8 / 49.1 ms | 32.8 / 54.0 / 72.6 ms | 67.6 / 150.4 / 279.2 ms |
| its step for the words, median / p95 | 0.4 / 1.1 ms | 0.7 / 1.9 ms | 2.3 / 12.8 ms | 18.0 / 105.8 ms |
| its step for the question's vector | 3.4 / 4.0 ms | 3.5 / 4.2 ms | 3.6 / 4.1 ms | 3.7 / 4.2 ms |
| its step for the vector search | 2.2 / 4.0 ms | 4.8 / 7.5 ms | 15.0 / 18.0 ms | 26.8 / 31.6 ms |
| its step for assembling the answer | 0.7 / 2.2 ms | 0.9 / 2.9 ms | 1.3 / 7.0 ms | 2.8 / 20.5 ms |
| questions of up to 8 words (433), median / p95 | 15.9 / 33.0 ms | 19.2 / 35.0 ms | 31.2 / 48.5 ms | 56.1 / 85.9 ms |
| questions of 16 words and more (201) | 16.2 / 32.9 ms | 21.8 / 36.6 ms | 43.4 / 61.2 ms | 127.7 / 185.1 ms |
| **The vector search against the exact ranking:** of the best 10 / of the best 200 | | .999 / .974 | .997 / .955 | .951 / .900 |
| **A cold question by words** reads, median / p95 | | | 8.1 / 22.2 MiB in 435 / 1,147 reads | 44.8 / 124.6 MiB in 931 / 2,855 reads |

How the rows were taken:

- A search is timed through the door by a client that connects anew for each question, which adds about 9 ms that
  no step counts. The times are those of the second round; the first round after the home was opened differs from
  it by less than 2 ms at the median at every size, since the whole store lay in the system's file cache. 35 of the
  1,000 questions hold more than 64 words and are searched by words for their first 64.
- The exact ranking is that of every row by its 8-bit code, made by the same engine with a patch that was never
  committed, after each of 200 questions (100 at the largest size); the worst single question found .775, .66 and
  .47 of its best 200.
- For a cold question the engine was started anew for each of 40 questions with no model set, and the bytes and
  reads its process asked of the system were counted; the system's own cache was warm, so the question took 23 ms
  and 57 ms at the median.
- In the changed sync nearly every file of the source holds a changed document (670 files at the largest size), so
  every file is read again.

**The bars of the ten-million sync.** The engine and the model worker together held 4.12 GiB at their peak, 226 s
into the sync while the words were indexed and 50 segments were live: 3.62 GiB besides the 512 MiB block cache,
under the 4 GB of #347. After the first five minutes the engine stayed at a median of 2.07 GiB and never passed
2.34 GiB. At most 57 segments were live, under the 64. The sync ended one second after its last passage was
encoded (#452), with segments of up to 2.5 million rows clustered on the way. In a sync of one million passages one
segment held at most 15 vector files at a time and 5 at the median, counted on disk twice a second; at the largest
size they were not counted.
A search takes 150 ms at p95, under its 400 ms (97 ms since the mend of the words step below). Two bars are
missed: the vector step takes 26.8 ms against 15 ms, and the vector search finds .900 of the exact best 200
against .953 (#763).

**What stays, and what grows.**

- *Stays:* the door (204 to 207 ms), the question's vector (3.4 to 3.7 ms), the second between the last passage
  and the end of a sync, the three files of a segment.
- *Grows with the store:* a first sync, at 0.56 to 0.65 ms a passage, which is the model's pace: at the largest
  size the stage that encodes was busy for 6,949 of the 6,953 s. The store, at 3.0 to 3.1 KB a passage. A sync with
  nothing changed, at 0.3 microseconds a document.
- *Grows, but slower than the store:* the time until every passage is found by words; the engine's memory; the
  live segments; the words step (7.8 times at the median for 13.4 times the passages); the vector search (about a
  millisecond more for each million rows beyond the first, since every centre of every segment is compared with
  the question).
- *Falls:* the share of the exact best 200 that the vector search finds, since a search reads at most 600,000
  entries whatever the store holds (until #777: section 23).

**Where the words step went, and what was mended (2026-12-30, #764).** Time marks in the word search (a copy
that was never committed), the same 1,000 questions on the 12.4 million passages, where the sync after a change
had left deleted rows in the segments:

- Of the 17.7 ms at the median and 100.6 ms at p95, **15.0 and 74.5 ms went into finding the lists, not into
  ranking** (2.5 and 28.1 ms). A segment that held any deleted row had every term's list read whole, one read for
  each range of 128 rows that holds the term, only to count the term's live entries for its rarity: 277,741 reads
  and 26.6 MB at the median for one question, 1.6 million reads and 208 MB at p95.
- **Mended:** the deleted entries are counted instead, by reading only the ranges that hold a deleted row. The
  count is the same number; of 300 questions asked through both builds, all 300 answers name the same passages in
  the same order. A test holds the number of reads (2 where 8 were made), another holds the count against a
  plain model for random lists and deleted rows.
- **After it,** 1,000 questions through the door, second round, median / p95:

  | | 926,269 passages | 12,418,309 passages |
  |---|---|---|
  | A search, before | 32.8 / 54.0 ms | 67.6 / 150.4 ms |
  | A search, after | 31.4 / 51.0 ms | 57.0 / 96.8 ms |
  | Its step for the words, before | 2.3 / 12.8 ms | 18.0 / 105.8 ms |
  | Its step for the words, after | 1.3 / 6.5 ms | 6.2 / 49.1 ms |
  | Questions of 16 words and more, before | 43.4 / 61.2 ms | 127.7 / 185.1 ms |
  | Questions of 16 words and more, after | 37.1 / 56.1 ms | 81.6 / 118.3 ms |

- **What is left of the step** (marked build, after the mend): finding the lists 3.2 ms at the median and 17.8 at
  p95, still one read for each range with a deleted row that holds the term (36,693 at the median); ranking 2.6 and
  31.5 ms. Ranking follows the entries scored (correlation .95). For questions of 16 to 31 terms the sweep scores
  98% of all ranges, 40 million entries at the median: with so many terms the sum of the ranges' best scores
  passes the 200th best row nearly everywhere, so the bound prunes nothing. Questions of up to 15 terms sweep 4%
  to 24% of the ranges.

**At 135 million passages,** 10.9 times the largest run, these numbers give:

- A first sync of about 21 hours on this card, every passage found by words after 50 to 90 minutes.
- A store of about 410 GB: 102 of words, 138 of texts, 153 of vectors, 15 of catalog.
- A sync with nothing changed in about 40 s; with one document in a thousand changed in about three and a half
  minutes.
- A search of about 180 ms at the median: 3.7 ms for the question's vector, about 150 ms for the vector search and
  about 25 ms for the words since their mend, whose p95 would be about 300 ms (120 and 740 ms before it). With
  the vector search that still passes the bar of 400 ms at p95 (#763, #764).
- Memory, if it went on growing by the passage as between the two largest sizes: about 15 GiB in a sync and
  9.5 GiB in a searching engine (#765).

**What these numbers cannot say.**

- How many segments are live in a larger sync: merges take more places as a store crowds, in steps.
- What the memory is made of. Only the centres are known: about a kilobyte for every hundred rows or so.
- A store larger than the memory left for the file cache. At 12.4 million passages all 37.6 GB lay in the system's
  cache; 410 GB cannot on a machine of 192 GB, and then each of a cold question's reads may go to the disk.
- Not measured: the fused ranking through the engine at this size, which needs the evaluation sets among the
  passages; the time and memory of clustering by itself (a segment of 2^24 rows did not occur).

## 23. Against Lucene, Tantivy and FAISS; a word ranking that leaves a range early; entries by the store's size

Measured on the reference machine on 2026-12-30 with release builds of v4 at `697f997a` and of the changes of #776
and #777. Two kinds of store: "with the sets" are the abstracts of section 22 with the twelve public question sets
synced in, so that a question has content that matches it (249,069, 1,085,659 and 12,577,699 passages; the largest
in five segments, without deleted rows); "without the sets" are the stores of section 22, where most questions
(finance, German, law) have nothing close. Switches for what was only tried stood in copies that were never
committed.

**The yardsticks for the words.** The same 11.6 million texts as an index of Lucene 10.6.1 (Java 25, its vector
module) and of Tantivy 0.27; 1,000 public questions as a union of their words, the best 200, the words step alone,
warm, the best of three rounds, on the largest store with the sets:

| | Median | p95 | 16 to 31 words | Index |
|---|---|---|---|---|
| sift before #776, its pool of 32 threads | 3.3 ms | 29.7 ms | 26.9 ms | 4.0 GB of lists and heads |
| sift since #776, its pool | 2.8 ms | 17.6 ms | 14.3 ms | |
| sift since #776, the engine held to one core | 10.0 ms | 80.7 ms | 65.2 ms | |
| sift before #776, held to one core | 11.9 ms | 138.6 ms | 124.1 ms | |
| Lucene, one thread | 3.4 ms | 37.6 ms | 30.8 ms | 2.0 GB |
| Lucene, 32 threads | 2.0 ms | 20.6 ms | 16.4 ms | |
| Tantivy, one thread | 31.9 ms | 93.4 ms | 82.4 ms | 2.0 GB |

- **What #776 changed.** For a range of 128 rows that may hold a result, the ranking added the entries of every
  word of the question. The words that more than a tenth of the passages hold carry 85% of a question's entries at
  the median, 90% in a question of 16 to 31 words. Now a row's words are added rarest first, and the range is left
  as soon as its best row so far, with all that the words still to come can add there, cannot enter the result.
  The bound is folded in the order of the adds, so no rounding can put it under a sum a row reaches.
- **The same answers.** On the largest store, without the reranker, all 908 public questions got the same
  answers in the same order from the build before and from a build with #776 alone. Their words step fell from
  5.7 / 31.6 ms to 4.6 / 19.8 ms, and for questions of 16 words and more from 17.6 / 42.3 ms to 12.5 / 30.6 ms.
- **One core.** Held to one core, sift needed 3.5 to 4 times Lucene's time and still needs 2 to 3 times; a profile
  of what is left is owed in #764.
- **Tried and not taken: very common words left out of the ranking.** Words held by more than a tenth of the
  passages left out: the words step of the 908 questions 6.5 / 37.3 ms → 4.4 / 16.9 ms, the final nDCG@10
  .6707 → .6727 (paired +.0020, range -.0003 to +.0051) and -.0004 (-.0022 to +.0014) over six stores of one
  subject each. A little faster than #776, but it changes answers and needs a share set by hand.
- **Quoted text.** 181 phrases of two neighbouring words from the questions: 17.6 ms at the median and 1,832 ms
  at p95, where Lucene with positions takes 0.3 and 13.5 ms. Lucene's index weighs 3.9 GB with positions and 2.0
  without (#778, #779, #780).

**The bars of the search, as the owner set them on 2026-12-30.** The final answer: nDCG@10 within .003 of the same
search with exact vectors. The search by meaning: recall@10 of .95 and recall@200 of .90 against the exact
ranking. Both on questions like and unlike the store's content, at every size measured. They take the place of
recall@200 of .953 and of 50 MB read for a phrasing; 400 ms at p95 and the memory bar stay.

**Recall against the entries read** (60 questions each, 3,200 rows scored again; best 10 / best 200):

| Entries read | 90 thousand passages, without the sets | 249 thousand, with | 926 thousand, without | 1.09 million, with | 12.4 million, without | 12.6 million, with |
|---|---|---|---|---|---|---|
| 16,000 (the least a search reads) | .950 / .901 | .978 / .947 | .818 / .745 | .968 / .891 | | |
| 20,000 | .963 / .920 | .982 / .959 | .837 / .770 | .972 / .905 | | |
| 40,000 | .990 / .960 | .992 / .980 | .902 / .840 | .982 / .939 | | |
| 80,000 | 1.000 / .973 | .997 / .988 | .948 / .895 | .988 / .962 | | |
| 100,000 | | | .957 / .906 | .992 / .968 | | |
| 120,000 | | | .962 / .918 | .995 / .971 | | |
| 160,000 | | 1.000 / .992 | .970 / .929 | .998 / .977 | | |
| 320,000 (300,000 at 12 million) | | 1.000 / .992 | .992 / .947 | .998 / .983 | .925 / .869 | .982 / .928 |
| 400,000 | | | | | .942 / .884 | .985 / .936 |
| 500,000 | | | | | .952 / .893 | .987 / .943 |
| 600,000 (every size, before #777) | 1.000 / .973 | 1.000 / .992 | .997 / .956 | 1.000 / .985 | .963 / .900 | .990 / .947 |
| 700,000 | | | | | .968 / .905 | .992 / .950 |
| 1,200,000 | | | | | .982 / .920 | .993 / .959 |
| 600,000, 800 rows scored again | .993 / .842 | 1.000 / .923 | .985 / .802 | .998 / .896 | .953 / .757 | .985 / .840 |

- **What #777 changed.** A search read 600,000 entries whatever the store held: a small store whole, and a store
  beyond 12 million passages too little. Now the entries follow the rows searched: 20,000 up to 90 thousand rows,
  100,000 at 926 thousand, 600,000 at 12.4 million, on straight lines between them and on by the last slope
  beyond. Each point is the least rung of the ladder that holds both bars on both kinds of question.
- **The rows scored again stay at 3,200:** with 800 the best ten are kept and up to a sixth of the best 200 is
  lost.
- **What it costs and brings.** The vector step at the median, and the final nDCG@10 of 908 questions, on the
  stores with the sets:

  | | 249,069 passages | 1,085,659 | 12,577,699 |
  |---|---|---|---|
  | Entries read since #777 | 35,221 | 106,957 | 607,743 |
  | The vector step before | 8.5 ms | 15.0 ms | 29.9 ms |
  | The vector step since | 5.0 ms | 7.4 ms | 30.2 ms |
  | Final nDCG@10 before | .7311 | .7151 | .6707 |
  | Final nDCG@10 since | .7321 | .7141 | .6707 |
  | The paired difference | +.0010 (.0000 to +.0025) | -.0010 (-.0033 to +.0002) | no question changed |

  The vector steps are taken without the reranker, warm, on a quiet machine.

- **The final answer does not see the vector search's losses:** with exact vectors (every entry read, 400,000
  rows scored again) the final nDCG@10 is .7311 against .7308, .7151 against .7151 and .6705 against .6707 at the
  three sizes; the paired difference at the largest is -.0002 (range -.0017 to +.0012).

**FAISS 1.16 on the largest store's own 8-bit codes** (clusters with RaBitQ, 16,384 clusters of 768 rows, 3,200
rescored, 200 questions): .892 / .806 of the best 10 / 200 at 49,000 entries read, .946 / .912 at 197,000,
.979 / .969 at 786,000; sift .982 / .928 at 300,000 and .990 / .947 at 600,000. A graph in memory (HNSW, 32
links) on 926,272 rows reached .960 / .936 at 17 ms on one thread, where sift's pool reaches .996 / .958 in 15.
No reason was found to change the codes or the clusters.

**Comparing every centre** is what still grows with a store: up to 10 of the vector step's 31 ms at 12.6 million
passages, and 353 MiB held in memory. A coarser level above the clusters lost quality (final nDCG@10 -.0044 with
four times the clusters wanted taken, -.0026 with eight); offline, on the store's 362,260 centres, a level of
k-means cells reached .934 of the nearest 100 clusters with 19% of the centres compared in full, a sketch of two
bits a dimension 1.000. That experiment goes on in #763.

**What this does to the reckoning for 135 million passages** (section 22), unmeasured: by the last slope a search
there reads 5.9 million entries, which makes its vector step 200 to 280 ms where 150 were reckoned with entries
that stayed at 600,000 and a recall that fell. The words step is reckoned at 10 to 15 ms at the median and 70 to
90 at p95, since a segment holds at most 2^24 rows and segments are ranked side by side.

## 24. The places of words, and quoted text found by them

Measured on the reference machine on 2026-12-30 with release builds of v4 at `11e9e989` and of the changes of #778,
#779 and #780. The stores: the abstracts with the twelve public question sets of section 23 at 249,069 passages,
synced whole, and the same sources at 12,577,699 passages synced without a model (words and text alone, ten
segments), since quoted text needs no vectors.

**What a store holds since #779.** For every entry of a word's list, the places of that word in the passage:
one byte for a place within 63 words of the one before, more for a form that spans several written words. The
places lie in two sections of the word file of their own, in ranges of 128 entries like the lists, so a ranking
reads none of them and a lookup of a few rows reads a few hundred bytes for each.

| | Before | With places |
|---|---|---|
| The store of 249 thousand passages with its vectors | 0.608 GB | 0.667 GB (+9.7%) |
| Its sync, with the model | 157.0 s | 162.8 s |
| Places a list entry, and a passage | | 2.3 bytes, about 237 bytes |
| The store of 12.6 million passages without vectors | | 25.3 GB, of it 2.93 GB places and 0.09 GB their heads |
| Its sync, without a model | | 358 s |

The places take 1.25 times the bytes of the lists they belong to. On the store of 12.6 million passages with its
vectors, 36.5 GB, they come to 8.3%. Lucene's index of the same texts weighs 3.9 GB with positions and 2.0 GB
without (section 23). The two sync times of the small store were taken beside other work and say only that the
difference is small.

**Quoted text.** 181 phrases of two neighbouring words drawn from the texts, each asked four times, the best of
the last three counted; the words step alone, on the store of 12.6 million passages, on a quiet machine. "Before"
is the build with #778 and #779, which checks the text of the best 4,096 rows of a segment and, where those do
not fill the answer, of every row that holds the words.

| | Median | p95 | Mean | Slowest |
|---|---|---|---|---|
| Before | 12.1 ms | 1,762 ms | 350 ms | 6,566 ms |
| By places (#780) | 7.8 ms | 65.3 ms | 19.0 ms | 121 ms |
| Lucene 10.6.1 with positions, the same texts (section 23) | 0.3 ms | 13.5 ms | | |

- **The same answers.** Asked for every answer they have, the two builds name the same 9,635 passages for the 181
  phrases, in the same order. No phrase got slower by more than 2.3 ms.
- **What the slow phrases were.** Two common words that rarely stand together: nearly every row holds both, few
  hold the phrase, and the text of a whole segment was read. Now the places of those rows are read instead, in
  lots on the pool, and the text of a row only when it is about to be kept.
- **What was left after this first part, and why it missed the bar of 30 ms at p95.** The phrases that take 80 to 120 ms have 200
  holders and more in every segment: each of the ten segments checks the text of its best 200, about 2,000 texts
  for an answer of 200. And a phrase of rare words still reads the whole list of each of its words to find the
  rows that hold both, which is most of the 7.8 ms. The second part, below, takes both away.
- **Spellings.** A passage's terms are now every form of every spelling the check of the text accepts, made by
  the same functions, so the index cannot lack a form the check would accept: a passage that writes a formula
  with lowered digits is found by the quoted halves of it, which it was not before.

**The second part of #780 (2026-12-30).** The same 181 phrases on the same store, the build that landed first
against the one that reads less, each asked twice in turn on a quiet machine:

| | Median | p95 | Mean | Slowest |
|---|---|---|---|---|
| The first part | 7.8 ms | 60.6 ms | 18.6 ms | 122 ms |
| Texts checked once across segments, lists read only where rows are open | 1.9 ms | 23.3 ms | 4.9 ms | 48 ms |

| Answers of a phrase | Phrases | Median, first part | Median since | Slowest since |
|---|---|---|---|---|
| Fewer than 20 | 113 | 6.0 ms | 1.3 ms | 12.7 ms |
| 20 to 199 | 50 | 21.1 ms | 6.0 ms | 27.6 ms |
| 200 | 18 | 50.4 ms | 11.2 ms | 47.6 ms |

- **The same answers again:** the same 9,635 passages in the same order as the first part and as the build before
  the places. Two phrases still take more than 30 ms.
- **What changed.** The segments of a phrasing hand on rows that stand by their places, and the texts are read
  best first over all of them until the answer is full, about 200 texts where each of the ten segments read 200.
  A word's list is read once, only in the ranges of 128 rows where rows are still open, the rarest word first,
  and a row's entry for its places is counted from the rows read instead of decoding the list again. The ranking
  passes over every range in which all rows are barred.
- **Searches without quotes are untouched:** the words step of the 1,000 questions takes 3.2 ms at the median and
  17.5 ms at p95 before, 3.3 and 17.5 ms since.
- **Against the bar and the yardstick:** the bar of 30 ms at p95 holds (1,762 ms before the places, 23 ms now).
  Lucene takes 0.3 and 13.5 ms on one thread, and reads no text.

## 25. Cluster centres ranked by a sketch, and a common word looked up only for the rows still in reach

Measured on the reference machine on 2026-12-31, quiet, with release builds of v4 at `5a1300b9` and of the changes of
#783 and #764. The stores are those of section 24 at 12,577,699 passages: the one synced without a model (words and
text alone, ten segments) for the words step, and one synced whole with its vectors (13 segments, 39.5 GB; that
first sync took 7,166 s) for whole searches. Every run was taken twice, the two builds in turn; both runs are
given where they differ.

**The word ranking (#764).** A question of many words used to add every entry of every word in a range of 128 rows,
though after the rare words only a few rows of the range can still reach the answer. The ranking now keeps what the
words still to come can add at most, lists the rows that can still reach the threshold once no untouched row can,
and looks a common word up for those rows alone where they are at most an eighth of its entries; a range in which
none can is left. The 1,000 public questions of section 23, each asked four times, the best of the last three
counted; the words step alone, in milliseconds as median / p95 / mean.

| | Before | With #764 |
|---|---|---|
| One core, all questions | 11.6 / 86.1 / 25.1 | 9.9 / 59.9 / 19.6 |
| One core, 1 to 8 words (433) | 6.5 / 21.9 / 8.4 | 5.6 / 18.7 / 7.3 |
| One core, 9 to 15 words (366) | 17.0 / 57.8 / 24.1 | 14.1 / 43.0 / 19.1 |
| One core, 16 to 31 words (145) | 70.7 / 119.2 / 70.5 | 50.4 / 83.8 / 50.8 |
| One core, 32 words and more (56) | 38.7 / 139.1 / 44.0 | 33.9 / 86.0 / 35.9 |
| The pool, all questions | 2.9 / 17.2 / 5.4 | 2.6 / 12.0 / 4.2 |
| The pool, 16 to 31 words | 14.0 / 23.9 / 14.1 | 10.0 / 16.9 / 10.2 |

- **The same answers:** the same passages in the same order for all 1,000 questions, on one core and on the pool;
  the tests hold the ranking to the exhaustive scorer to the bit.
- **Where it helps:** the long questions, whose common words fill most ranges: a fifth to a third less time. The
  count that locks it: 9,281 entries scored where there were 33,792, on a fixed store.
- **What still bounds the step** is that every segment is ranked from a threshold of nothing; carrying the
  threshold from segment to segment is the second part of #764.
- **A list that is damaged is refused:** since a lookup finds a row by the order of a range's entries, a range
  whose entries do not rise is told as damage, where the ranking before would have added them in any order.

**The centre sketch (#783).** Every clustered file's centres are held in memory to be compared with each question,
360 thousand of them on this store, and that comparison was a quarter of the vector step. Each centre now
has a sketch of two bits a dimension beside it, 264 bytes; a question ranks every centre by its sketch and
compares in full only the centres whose clusters, best first over all segments, hold four times the entries the
search will read. The 908 questions with judged answers, each build with a model worker of its own; a step's
time in milliseconds as median / p95.

| | Before | With #783 and #764 |
|---|---|---|
| The vector step, without the ranking model | 28.1 / 37.5 and 26.7 / 38.7 | 23.8 / 30.0 and 23.8 / 30.7 |
| The vector step, with the ranking model | 30.1 / 39.4 and 29.8 / 39.1 | 25.4 / 30.8 and 25.3 / 31.1 |
| The words step of these questions | 5.6 / 22.9 and 5.5 / 22.5 | 4.9 / 19.4 and 4.7 / 18.1 |
| All steps of a search, the medians summed, without and with the ranking model | 54.7 and 77.4 | 50.2 and 71.7 |
| nDCG@10, without and with the ranking model | .6523 and .6706 | .6523 and .6706 |

- **The answers:** with every passage of an answer named (176 at the median), 907 of 909 questions get the same
  list; the other two differ by one passage, at places 26 and 99 of about 190. Relevant passages in the best ten
  and in the whole answer are the same. With three times the entries in place of four, 8 questions differed
  by one passage each, for no time that shows (taken beside other work); so it is four.
- **Between two runs of one build** the answer is the same for all 909 questions, in the same order, also with
  the ranking model: here each build had its model worker to itself. Where engines share one, a question's rows
  ride in calls beside those of others, and the order of close answers can differ between runs (#775).
- **The memory** it takes is 264 bytes a centre beside the centre's own values, which the owner accepted for the
  time (2026-12-30); what the engine holds in all is the matter of #765.

## 26. One order for one search, whatever else the model worker does

Measured on the reference machine on 2026-12-30 and 2026-12-31 with release builds of v4 at `5a1300b9` and of the
change of #775, on the store of 12,577,699 passages with its vectors (section 25), the 908 questions with judged
answers, the ranking model on, every passage of an answer named.

**The cause.** With the ranking model on, two runs of one build put a few close answers in a different order.
One and the same model call is exact: of 20,000 scores none differs between two runs, on both routes of the card.
A pair's score moves with the shape of the call it lies in: with the length the call is padded to (221 of 221
pairs, by up to 0.017, on the route with built engines) and, on the other route of the card, with the number of
rows too (0.006). And the shape was not fixed: a list was cut into calls by the call size the worker had measured
on the device, which follows its timing trials, and into calls of one pair before a model stands.

**The mend.** The pairs of a search go shortest first, 20 a call; the worker runs the pairs of a call in groups
by their own length rounded up to 128 tokens, each group padded to exactly that, a group of one pair as two rows.
A pair's score then depends on the pair and on the list it belongs to, not on the moment.

| The rank step, median / p95 / mean ms | Before | With #775 |
|---|---|---|
| Each build with a model worker to itself, quiet machine | 18.8 / 21.3 / 17.7 | 17.2 / 20.4 / 16.6 and 17.6 / 21.1 / 17.1 |
| A second engine asking the store of 249 thousand passages, four at a time, through the same worker | 56.2 / 75.7 / 62.5 and 60.2 / 81.1 / 64.8 | 53.6 / 74.3 / 58.1 and 56.2 / 79.5 / 60.3 |

| Questions of 909 answered in the same order by two runs | Before | With #775 |
|---|---|---|
| Each build with a model worker to itself | 909 | 909 |
| A second engine on the same worker | 903 | 909 |
| The quiet run against the run beside the second engine | 904 | 909 |

- **The order holds where it moved,** and it costs no time: the groups pad less than one call padded to its
  longest pair did. nDCG@10 is .6706 before and after.
- **The call size of the ranking model is no longer measured:** 20 pairs is the list of one phrasing and the
  smallest size every ranking engine is built for, so every device takes it; a measured size is what made the
  score depend on the moment.
- **One form was tried and left:** every call run once at one shape, padded to the model's longest. It keeps
  the order as well and is slower at the median (19.2 ms quiet, 62 to 66 ms beside the second engine).
- **What is left of #775:** a question's own vector moves with the shape of its call in the same way (one or two
  questions of 909 where engines share a worker); that is its second part.

## 27. The word ranking carries its threshold from segment to segment

Measured on the reference machine on 2026-12-31 with release builds of v4 at `85ce8ddc` and of the second part
of #764, on the store of 12,577,699 passages without vectors (ten segments), the 1,000 public questions of
section 23. The machine carried other work during these runs, so each was taken twice with the builds in
turn; the quiet figures come with the measurement of all sizes (#781).

**What changed.** Each segment was ranked from a threshold of nothing, and the answers were merged afterwards:
every segment after the first did work that the rows already found made needless. A phrasing now has one
threshold for all its segments: the score that the wanted number of best rows found so far, in any segment,
has reached. A segment begins from it and raises it, also while others are ranked at the same time; a row is
left only when its score lies strictly below it, so rows that tie at the edge still reach the merge. Lucene
carries its minimum competitive score from leaf to leaf, and between slices searched at once, in the same way.

| Entries scored a question, in thousands, by segment in turn | Sum |
|---|---|
| Before: 329, 333, 333, 317, 88, 62, 10, 53, 324, 4 | 1,859 |
| With the shared threshold: 329, 306, 282, 258, 63, 42, 4, 33, 252, 0 | 1,573 (15% fewer) |

| The words step, median / p95 / mean ms | Before | With the shared threshold |
|---|---|---|
| One core | 10.4 / 64.8 / 20.8 and 11.6 / 74.2 / 23.3 | 8.4 / 59.0 / 18.1 and 9.3 / 67.1 / 20.4 |
| The pool | 3.2 / 14.8 / 5.2 and 3.1 / 14.1 / 5.1 | 2.7 / 14.3 / 4.7 and 2.4 / 12.5 / 4.4 |

- **The same answers:** the same passages in the same order for all 1,000 questions in all eight runs.
- **Where the gain is and is not:** a fifth less at the median and a tenth at the mean; the slowest questions
  gain least, since their first segments still pay in full.
- **A segment that breaks off** after its rows raised the threshold would shut out rows of the others: the
  phrasing is then ranked again from a new threshold. Quoted text shares none.

## 28. What the engine's memory is made of, and what of it grows with the store

Measured on the reference machine on 2026-12-31 with release builds of v4 at `85ce8ddc` and of the change of #765, on
the store of section 25 with its vectors (12,577,699 passages in 11,729,636 documents, 13 segments, 360,054 clusters,
39.5 GB) and on first syncs of the same documents by words alone. MB and GB are powers of ten, MiB and GiB of two.
Other work ran on the machine at times, so the builds were taken in turn.

**How it was counted.** A program outside the repository opened each file of the store with sift's own readers under
an allocator that counts every byte asked for: the exact size of each structure. The same allocator, put under the
whole engine, noted the call stack of one allocation in every MiB, so that what lives is known by the code that made
it, and asked Windows which pages of the process are in memory. After 455 questions 1,155 MB lived: 465 for the
clusters, 89 for the opened state and its filter, 543 for cached blocks and 27 to find them by, 25 for the tokenizer.
That is 1,149 of 1,155 MB; 6 MB are small things not told apart.

**The parts that grow with the store.** A searching engine holds the first six; a sync holds all but the clusters.

| Part | Grows with | One unit | At 12.6 million | At 135 million | Why it stays, or its bound |
|---|---|---|---|---|---|
| Centres of the clusters, as 8-bit codes | clusters, one for 35 passages | 1,024 bytes a cluster, 29.3 a passage | 369 MB | 3.96 GB | every question is compared with a part of them that is spread over all; see below |
| Their sketches, and where each cluster begins | the same | 268 bytes a cluster, 7.7 a passage | 97 MB | 1.04 GB | read whole by every question |
| Checksums of the files' blocks | bytes stored, 8 for each block of 4 or 64 KiB | 4.2 bytes a passage | 53 MB | 0.57 GB | every read from a file is checked against them; read from the file instead they cost a second read for each |
| The catalog's sparse indexes and checksums | documents | 1.2 bytes a document | 14 MB | 0.15 GB | one entry for 128 paths and one for 256 contents |
| Filter of the paths, filter of the contents | documents | 10 bits a document each | 15 MB each | 0.16 GB each | loaded by the first lookup of a path or a document; spare a read in every segment that lacks it |
| Sparse indexes of rows, keys, hashes and terms; dead and marked rows | passages, documents, terms | 0.7 bytes a passage | 8 MB | 0.09 GB | one entry for 128 rows, 1,024 keys or 4 KiB of terms, and two bits a passage |
| **Sum** | | 45 bytes a passage | **569 MB** | **6.1 GB** | |
| Addresses of the records a sync has met | records, for the whole sync | 21 bytes a slot, 30 a record as the tables double | 352 MB | 5.6 GB | **bounded now:** 12 to 21 MB from the first minute on, by what is read between two publishes |

**The parts that do not grow.**

| Part | Holds | Bound |
|---|---|---|
| Block cache of a collection | 512 MiB of blocks, about 840 MB of memory | its budget; see below for the difference |
| Buffers and freed memory the allocator keeps for the 32 threads | 0.24 GB in pages for buffers of 84 to 512 KiB, of which a sixth is in use, and 0.15 GB of stacks and free pages | threads times size classes |
| Tokenizer, program and libraries | 25 and 33 MB | the model, the build |
| One question under way | 18 MB at the median, 71 at most | the ranges of its words and a list of 8 bytes a cluster: this grows with the store, to about 0.2 GB at the median and 0.8 at most, and is freed with the answer |
| A sync by words, at the most it had alive | 1.95 GB: block caches .50, segments being built .43, merges .36, files read .29, documents derived .22, claimed contents .08, publishing .08 | two caches of 512 and 64 MiB, the rooms between the stages, 2 to 6 merges at once, spools of 16 MiB, a segment of at most 2^24 rows |

In its first minutes a sync fills every stage at once and holds 1.4 GB, a third of it segments being built; what it
holds more later is the caches filling and the merges growing to large segments. What the system counts for the
process is half as much again, since 32 threads allocate and free without pause.

**What was mended.**

- **The addresses of records.** A sync remembered the address of every record it met, to refuse a second record of the
  same address. The state published every two seconds holds the same knowledge, so an address is now remembered only
  until the store has taken it in, and after that asked there. The catalog's filters answer that without a read for
  more than nine in ten new addresses.
- **What a reader holds whole is no longer held by the block cache too.** The centres went through the cache on their
  way into memory: they took 369 MB of its 537 with blocks that nobody read again, and until a file's last block had
  come they lay in memory twice. Such a section is now read past the cache, 8 MiB at a time. At 135 million passages
  the first question could have held 4 GB beside the 4 GB that stay; now it is at most 8 MiB for each thread.

| | Landed | With the change |
|---|---|---|
| The engine after the first whole answer | 1,223 and 1,244 MiB | 811 and 804 MiB |
| After 455 questions, when the cache is full | 1,768 and 1,847 MiB | 1,768 and 1,925 MiB |
| A first sync by words: median | 2,358, 2,509, 2,549 and 2,680 MiB | 2,266 and 2,389 MiB |
| its largest | 3,588, 3,640, 3,807 and 3,901 MiB | 3,185 and 3,147 MiB |
| its time | 370, 366, 400 and 425 s | 381 and 413 s |
| its processor time, last pair | 4,197 s | 4,230 s |
| A search's vector step, median / p95 | 24.3 / 28.2 ms | 23.8 / 28.0 ms |
| its words step | 4.0 / 13.7 ms | 4.0 / 14.1 ms |
| all its steps | 53.2 / 69.8 ms | 51.7 / 68.3 ms |

The search times are of the 908 questions with judged answers, asked seven times of each build in turn, the best of
the seven counted for each question, since other work ran beside most runs: single runs gave medians of 25.8 to 30.0
ms for the landed build's vector step and 25.1 to 30.5 for the change's.

- **The answers** are the same for all 908 questions, passage by passage, in every one of these runs. The lookup of an
  address first cost the sync time (414 and 437 s): 32 threads queued for the lock of one filter. The filter is now
  read without a lock and asked before the search among the paths: a path that no layer holds takes 3 to 4.5
  microseconds on 32 threads where it took 13 to 14.
- **A searching engine holds no less once its cache is full:** the room the centres took is filled with blocks that
  questions do read.

**At 135 million passages** a searching engine holds 6.1 GB that grew with the store and about 1.4 GB that did not:
7.5 GB, where section 22 reckoned 9.5 GiB. A sync by words holds 1.1 GB that grew (no search has loaded the
clusters), 1.0 more than here, where its largest was 3.3 GB: 4 to 5 GB in all; with the addresses it would have been 10.
Either fits a machine of 16 GB with room for the models; a home that is searched while it syncs needs about 10 GB.
The goal of [storage.md](storage.md) 3, 4 GB for 100 million passages besides the cache, is missed by an eighth:
4.5 GB.

**What could still go, measured and not built.**

- **Centres at 4 bits a value.** 512 bytes a centre in place of 1,024: the clusters fall from 465 to 281 MB here and
  from 5.0 to 3.0 GB at 135 million, and the whole that grows to 4.1 GB, 3.1 for 100 million passages. Tried in a copy,
  three runs beside three of the change: the engine 0.2 GB smaller, no step slower (vector step 24.1 / 28.1 ms beside
  24.4 / 28.9, the best of three counted), nDCG@10 .6523 and the relevant passages in the best ten .7237 as before. The
  best ten are the same for 879 of 908 questions and the whole list for 370, since other clusters lie at the edge of
  what is read; nDCG changes for 3 questions, by -.00007 in the mean over all.
- **Blocks of the cache in memory of their own size.** A cached block carries 16 bytes of its owner's count in the
  same allocation, so 4 KiB take the allocator's next size, 5 KiB, and 64 KiB take 80: 543 MB of blocks lay in
  812 MB. Kept apart from the count they would take about 600: 0.2 GB of every engine whose cache is full.
- **Centres on disk** behind a coarse level lose recall (section 16). Read for the compared clusters alone they would
  add some 70 MB of reads to each question, more than the 46 MB of entries it reads now.

**How others hold these parts.** FAISS counts the coarse centroids and at least 16 bytes for each list as memory beside
the lists themselves, which may lie in mapped files [faiss wiki, Indexing 1G vectors]. Lucene moved its index of terms
from the heap to mapped files, against the objection that access to it is random and slow once the system's cache does
not hold it [LUCENE-8635, apache/lucene#9681]. Tantivy keeps nothing in memory of its own and leaves all to mapped
files [fulmicoton.com, behold tantivy]. Elasticsearch's DiskBBQ quantizes the centroids too, and looks at no more than
two layers of them [elastic.co, DiskBBQ]. sift maps no file ([storage.md](storage.md) 2), since a mapped read has no
deadline and a drive that fails under it ends the process; what is small and read at random stays in memory, and the
rest goes through a cache of known size.

**What stays unexplained or unmeasured.**

- 6 MB of what lives in a searching engine. Of the resident 2.0 GB, about 0.4 GB is memory that was freed and that
  the allocator still holds; asked to give it back, it did so only in part. It follows the threads, not the store.
- A sync with an embedding model at this size: its first minutes hold the rows and vectors under way as well, whose
  number is bounded by the calls in flight and by what is encoded between two publishes. Section 22 measured 3.69 GiB
  with it.
- Everything at 135 million is reckoned from one store by the unit, not measured; a larger store has larger segments,
  whose merges fill their spools, and more terms, which grow more slowly than the passages.
- Documents that wait for a reading model, and files that hold others (mail with attachments, archives), are
  remembered by a sync for its whole length, by reading the code some 100 bytes each; this store has none.

## 29. A package has the same name from every system, by design

Checked on the reference machine on 2026-12-31 with release builds of the change of #771 for Windows and for Linux:
each packed the six published models that sift provides or is about to.

**What changed.** The packer computed its tables (the rotary positions, the layout model's places and anchors, the
scales of attention) with the functions of the system's maths library. That a package had the same bytes, and so the
same name, from Windows and from Linux was a property of how those libraries round, and for the layout model it had
failed once. The packer now computes them with maths written in Rust that is built into the program (the crate
libm 0.2.16, without its paths for single processors), behind one module, `crates/infer/src/pack/maths.rs`; a test
reads the packer's sources and fails where another file names a maths function of the standard library.

| Model | Name before | Name now, from Windows | From Linux |
|---|---|---|---|
| Embedding, voyage-4-nano | 3d0d5b6e | cc962a59 | cc962a59 |
| Ranking, multilingual-reranker-base | f4e5dfe1 | f4e5dfe1 | f4e5dfe1 |
| Layout | 8c44206b | 8c44206b | 8c44206b |
| Lines | 4c702c3e | 4c702c3e | 4c702c3e |
| Reading | 5d3af948 | 5d3af948 | 5d3af948 |
| Describing | 7bcbd289 | 7bcbd289 | 7bcbd289 |

- **One name changed.** In the embedding package one file differs from the one published before, the graph for the
  processor, by two bytes: one value of a table rounds the other way. Every other file is the same byte for byte,
  and the package passes its reference check. The package of that name replaced the old one on its host, compared
  file by file after the upload, and the table of provided models names it. Nothing was released under the old name.
- **The same from both systems:** a name is the hash of a package's contents, so six equal names are six equal
  packages; for the embedding package the files were compared byte for byte as well.
- **Not checked:** a Mac. The maths is the same code there; the runtime that writes the reference vectors is not.

## 30. A wave of work on many cards loads a model only where it has work for it

Reckoned on 2026-12-31 by the planner's simulated machines, v4 at `ed714226` and the change of #760: equal cards of
24 GB, all five models, work that comes in waves. No real card was used.

**The cause.** The fault began at two cards, not at eight: three of ten loads there already ran nothing, and the
property that looks for such loads allowed ten more loads than calls and so hid it. The traced run (eight cards,
the third seed) showed two faults. At 12 s the size of a model's call was not yet known and counted as nothing, so
eight copies of the page model were reckoned to finish in 5.25 s against 7.0 s for one, and one call then took the
whole wave. At 70 s copies that the planner remembered stayed, because 7.002 s counted as later than
7.001999999999999 s.

**The mend.** The simulation first, as the owner decided for this issue: its calls are cut at rows times units a
row, reading and describing count crops, and its world plans again at once after a model has left. Then the
planner: a call is taken to carry at least the rows of its form, and a search is one call; a difference below the
planner's own threshold no longer decides; a copy that lies on a card counts as serving until it is put out, and
keeps its size until its first call; a model is planned for no more copies at once than its waiting work makes
calls.

| Cards | Loads before, for 28 calls | Loads after |
|---|---|---|
| 2 | 12 | 12 |
| 3 | 16 | 14 |
| 4 | 19 | 16 |
| 5 | 22 | 18 |
| 7 | 26 | 18 |
| 8 and 16 | not counted (21 and 22 loads for 9 calls in the simulation as it was) | 18 |

- **None of the loads after the mend runs nothing.** A property of its own now says so for exact first guesses on
  equal cards, and the two cells of the issue are in the suite.
- **One expectation changed:** on two unequal cards a plan makes 5 shifts and takes 43.76 s where it made 6 and
  took 43.69 s: one load fewer for 0.07 s.
- **A device whose memory cannot be read.** With the simulation accurate, one such device refused the same form
  three times: a landing had erased what the refusal before it had taught. The ledger of such a device now keeps
  the least sum of weights that did not fit there, also after the refused form has landed alone, and models whose
  weights reach it are neither planned nor granted together; one model alone always is. The note goes when a
  reading shows memory taken, when the device's size changes, when that much lands after all, or when a model
  there is named anew.

**The planner's own time for one first plan** (a release build on a busy machine):

| Cards | One model: reckonings, time | Five models: reckonings, time |
|---|---|---|
| 1 | 5, 0.08 ms | 136, 0.5 ms |
| 4 | 41, 0.08 ms | 816, 4.7 ms |
| 8 | 129, 0.34 ms | 584, 2.8 ms |
| 16 | 129, 0.37 ms | 584, 2.8 ms |

Before, sixteen cards took 2,433 and 1,891 reckonings, up to 22 ms: models without work and repeats of equal
empty cards are now skipped, and a plan no longer tries to drop the places of idle models. Once measured times
differ between cards they are no longer equal, and the growth by rounds, places and steps returns.

**What is left.** A model that embeds or ranks has tokens as its units, so the rows of its form understate a
call, and its first wave may still be planned for one copy too many. On unequal machines (24, 12 and 8 GB; 4 and
48 GB) with rare searches, and with loads guessed ten times too fast, the new property still finds copies that
run nothing. Planning again at once after a refusal starved a model for over 400 s in two cells and was left out
of the simulation. Real cards and Linux were not checked.

## 31. Why a search now and then lost its meaning, and what a question's vector depends on

Measured on the reference machine on 2026-12-31 with release builds of v4 at `953e109c` and of the second part of
#775. Whole searches went through the HTTP door on the store of 12,577,699 passages with the 909 questions of section
26, every passage of an answer named; the bits of vectors were compared by a program of its own that calls the model
worker's session directly.

**What had been seen, and what it was.** With the ranking model off, two runs of one build gave another answer to 2
of 909 questions where other engines used the same worker, and a run of the first part of #775 to 1 of 909. It had
been put down to the question's vector. The runs kept from then say otherwise: in each case one of the two answers
says that meaning was left out because its model was still loading. No vector had moved. There are two causes, and
only the second is about the vector.

**The first cause: the planner put the model out between two searches.** How long an idle model of search stays was
learned as the span that costs least over the last 64 pauses between searches. After 64 quick ones that is the
longest of them, a fraction of a second, so the first pause a little longer put the model out, with the reason
"nothing waits for it". On the store of 249,069 passages: after 80 quick searches, whose longest pause of the last 64
was about 36 ms, `status` showed the model gone from the card .3 s after the last search. The next search loaded it
again, on the same card in the same form, and its encode step took 1.0 s. Where such a load takes more than twice
its usual time a search does not wait for it: the question is then embedded nowhere, and the words answer alone.

It was met once as it happens, in a quiet run of the build before with the ranking model on. Question 570 took 362
ms, longer than any of the 64 before it; both models were put out; question 571 took 5.3 s, and 572 and 573 were
answered without meaning, other from the first place on.

| | Before | With #775, second part |
|---|---|---|
| 80 quick searches, then 20 pauses of 1.1 to 4 s: searches that met a model put out | 2, each at a new longest pause | 0 |
| The large store, ten runs of each build: runs in which a search lost its meaning | 1 (2 questions) | 0 |

**The mend.** A stay is now nothing, five minutes, or as long as a longer pause that was seen. Loading a model anew is
charged as five minutes of holding it, so a shorter stay can never be the safe choice against a pause that the
samples did not show. With five minutes among the candidates it ties with the longest short pause and wins the tie;
pauses below it are no candidates at all, so that a few long pauses among many quick ones do not pull the stay down
to a fraction of a second. Bounding a learned stay to a safe range is what the literature on such choices advises
[2603.29233]. A stay then still held no device against waiting work or a shortage of memory; since section 37 it
holds one against a sync's work.

**The second cause: the shape of the call, on the card's route without a built engine.** One and the same call is
exact on every route. The questions whose vector changes a bit when only the call changes:

| What changes | Built engine | The card's other route | Processor, 24 questions |
|---|---|---|---|
| Nothing: the same call again | 0 of 909 | 0 of 909 | 0 |
| Padding, to the next 512 tokens (processor: to 128) | 0 of 909 | 855 of 909 | 0 |
| Rows, 1 against 2 to 32 of the same (processor: 2 and 4) | 0 of 200 | 200 of 200 | 0 |
| Other neighbours in a call of the same shape | 0 of 200 | 0 of 200 | not measured |
| 2, 5, 16 questions of a search in one call against each alone | 0, 0, 0 of 909 | 908, 909, 909 of 909 | not measured |

They move by up to .0012 in a value, at a cosine of at least .99994. A search of one phrasing was never touched, since
its call holds one row. A search of several was: before a model stands its phrasings go one a call, later together,
and where they are cut follows the call size measured on the device.

**Not mended, and why.** A mend was built and measured, and left out by the owner's word of 2026-12-31. In it the
worker ran the questions of a search in shapes that follow from each question alone: on a card padded to the next
step of its own length, in runs of as many rows as fit 512 tokens. That made every vector on the card's other route
the same bits alone and in company. Three things stood against it.

- **It mended nothing that was seen.** Every difference between two runs was the first cause.
- **It cost every search of several phrasings,** which is how an agent asks. Measured by the reviewer on a quiet
  machine (no other work of sift's on it, the processor at 0 to 3% between runs, the card idle at its full clock),
  v4 at `0eee40e7` against the build with it, each run twice, median / p95 of the encode step in ms: one phrasing
  3.8 / 4.4 without and 3.8 / 4.3 with it; five phrasings 3.9 / 8.4 without and 6.7 / 17.5 with it; twenty 5.1 /
  32.8 without and 10.6 / 50.2 with it. Phrasings of different lengths went in runs of their own, and a run on the
  built engine costs about 2.8 ms however small it is.
- **The route it protects is to go** once the built engine is the one route of a card (#277).

So on the card's route without a built engine a question's vector still depends on what shares its call. A search
of several phrasings is one call there, and the same call each time once its model stands.

**What landed, measured.** By the reviewer on 2026-12-31 between 16:39 and 17:19: v4 at `0eee40e7` against the build
that landed (the stay of a model, the join of an engine below, and the third part of #764, section 32), on the store
of 12,577,699 passages with `size` 20,000: 3,633 questions of one phrasing, 909 searches of five phrasings and 455 of
twenty. The runs of v4 are those of the quiet afternoon above, with one of five and one of twenty phrasings taken
again between the runs of the new build; the processor stood at 0 to 21% at the start of a run. Median / p95 in ms.

| | v4 | The build that landed |
|---|---|---|
| Five phrasings: encode step | 3.9 / 8.4, 3.9 / 8.4 and 3.9 / 8.3 | 3.9 / 8.3 and 3.9 / 8.3 |
| the words step | 13.9 / 44.9, 14.7 / 41.2 and 13.9 / 43.9 | 12.6 / 34.0 and 12.0 / 38.5 |
| the whole search, sum of the steps' medians | 158.7, 160.9 and 159.9 | 160.0 and 157.7 |
| Twenty phrasings: encode step | 5.1 / 32.8, 5.1 / 32.5 and 5.1 / 32.4 | 5.1 / 32.8 and 5.1 / 32.6 |
| the words step | 55.6 / 137.1, 58.2 / 141.3 and 57.8 / 148.6 | 47.5 / 120.0 and 45.1 / 115.2 |
| the whole search, sum of the steps' medians | 590.6, 592.7 and 598.3 | 588.1 and 586.3 |
| One phrasing: encode step | 3.8 / 4.4 and 3.7 / 4.2 | 3.9 / 4.5 |
| the vector step | 26.4 / 33.6 and 24.0 / 31.2 | 27.5 / 33.9 |

- **The same answers as v4:** the same passages in the same order for 3,633 of 3,633 questions with the ranking
  model off and with it on, for 909 of 909 searches of five phrasings and for 455 of 455 of twenty; nDCG@10 is .6498
  without and .6761 with the ranking model for both builds.
- **The same answers beside a second engine:** while another engine searched through the same agent, four searches
  at a time with the ranking model on, two runs of 909 questions gave the same order for 909 of 909, with the
  ranking model off and with it on, and the same as the quiet run for 909 of 909 each.
- **Not given:** the run with the ranking model on and the words step alone were taken while other work used 13 to
  74% of the processor, so their times decide nothing; the words step alone stands in section 32.

- **What still moves a vector is the form of the model.** An engine built for 32 rows gives all 909 questions other
  bits than one built for 16 or for 64, by up to .0008 at a cosine of at least .999997. With one engine beside the
  package, which is what `sift-model engine` builds unless it is told a size, a card always serves the same form.
  Several can meet where more sizes were built, where several cards serve side by side, or while the processor
  serves because no card can take the model, a load on the card failed or the card proved slower. The planner
  chooses at each load, by the memory that is free, the speed measured and the work that waits.
- **A load that comes for another reason can still cost a search its meaning:** where a shortage of memory puts a
  model out and its load runs long, the search answers by its words and says so (#749).
- **An engine that joined held every search of the others up for .8 to .9 s,** in four of four joins, because the one
  thread of the agent that serves all engines read the recipe and the tokenizer of both models again for each device
  before it took the next call. They are now read once for a package, on a thread of their own, and what the prices need
  is kept with the model, so that a second engine's join has none of them read and in four of four joins held up no
  search.

## 32. The word ranking decodes its lists inside the blocks of the cache

Counted on the reference machine on 2026-12-31 with v4 at `ed714226` and with the third part of #764, on the store of
12,577,699 passages without vectors (ten segments) and the 1,000 public questions of section 23.

**Where a long question's time went.** Samples of the engine held to one core, questions of 16 to 31 words: the ranking
took 67 to 69% of the engine's cycles. Of the ranking, 53% decoded and summed entries and a third went into reading
the lists through the block cache: 12% copied bytes out of its blocks, 7% read blocks that the cache lacked, the rest
found blocks, waited for the lock of a shard and allocated. A quarter of the ranking was spent on the 64 ranges scored
first, two thirds of that on reading them, each range of each word by a read of its own. For quoted text the copies
under the reading of its lists did not show in the samples; that reading is left as it was.

**What changed.** A ranking took 64 KiB of a word's list at a time out of the cache, in a copy, and used a fifth of it.
Now it borrows the block that holds a range, decodes the range where it lies, and keeps the block until the word needs
another, from the ranges scored first on. Only a range that lies in two blocks is joined in a copy, at most 256 bytes
where a block begins; the decoder sees one run of bytes either way. RocksDB lends its cached blocks in the same way and
copies what does not lie in one piece (its PinnableSlice, 14% more reads a second at values of 1 KB and 34% at 10 KB).

| A question, over ten segments | Before, mean / median | Decoded in place, mean / median |
|---|---|---|
| Bytes copied out of the cache | 17,491,163 / 3,576,799 | 2,233 / 662 |
| The same, 16 to 31 words | 60,174,715 / 61,421,578 | 7,640 / 7,420 |
| Entries taken from the lists | 8,745,582 / 1,788,400 | 1,756,749 / 272,546 |
| Trips to the cache | 4,769 / 3,204 | 1,485 / 748 |
| Entries scored | 1,573,286 / 182,955 | 1,573,286 / 182,955 |

- **The same answers:** the same rows with the same scores to the bit in every segment for all 1,000 questions, ranked
  segment after segment, and the same number of entries scored for each.
- **What a ranking holds:** one block of 64 KiB for each word, so at most 4 MiB for the 64 words a phrasing may have, in
  each segment that is ranked. A borrowed block that the cache drops meanwhile lives until the word needs another one.
  Before, each word held a copy of up to 64 KiB beside the cache's own block.
- **What stays as it was:** a block is checked against its checksum when it enters the cache, and a read that goes to
  the file keeps its deadline.

Measured by the reviewer on 2026-12-31 between 14:52 and 16:14 on a quiet machine (no other work of sift's on it,
the processor at 0 to 11% at the start of a run, the card idle at its full clock): v4 at `0eee40e7` against that
build with this change and the second part of #775 as it was first built (section 31; what was left out of it
afterwards lies in the model worker and touches no word), the two in turn, every run twice. Every question
asked four times, the best of the last three counted; the words step in milliseconds as median / p95 / mean.

| The words step | Before, both runs | Decoded in place, both runs |
|---|---|---|
| One core, all 1,000 questions | 7.9 / 53.9 / 17.0 and 7.8 / 54.0 / 16.9 | 6.9 / 49.7 / 15.2 and 7.0 / 48.6 / 15.2 |
| One core, 1 to 8 words (433) | 4.3 / 15.4 / 5.8 and 4.2 / 15.5 / 5.8 | 3.9 / 14.1 / 5.3 and 3.9 / 13.7 / 5.3 |
| One core, 9 to 15 words (366) | 11.1 / 37.5 / 16.6 and 11.0 / 37.3 / 16.5 | 9.8 / 34.3 / 14.8 and 9.9 / 34.0 / 14.8 |
| One core, 16 to 31 words (145) | 45.1 / 76.1 / 45.4 and 44.7 / 78.5 / 45.4 | 40.2 / 71.3 / 41.2 and 41.1 / 70.9 / 41.0 |
| One core, 32 words and more (56) | 30.2 / 79.6 / 32.7 and 29.7 / 78.0 / 32.4 | 25.7 / 72.0 / 27.9 and 25.4 / 71.1 / 27.9 |
| The pool, all questions | 2.1 / 11.4 / 3.9 and 2.2 / 11.3 / 3.9 | 2.0 / 10.1 / 3.5 and 2.0 / 10.4 / 3.5 |
| The pool, 16 to 31 words | 9.5 / 16.2 / 9.6 and 9.5 / 16.2 / 9.6 | 8.7 / 14.3 / 8.6 and 8.7 / 14.5 / 8.6 |

In whole searches on the store with vectors (3,633 questions of one phrasing, `size` 20,000) the words step takes
4.4 / 18.9 and 4.0 / 16.2 ms before (median / p95) and 3.6 / 14.3 and 3.6 / 14.8 after; with five phrasings 13.9 /
44.9 and 14.7 / 41.2 before and 12.7 / 40.2 and 12.5 / 42.0 after; with twenty 55.6 / 137.1 and 58.2 / 141.3 before
and 51.0 / 116.0 and 48.2 / 118.3 after. The same passages came in the same order for all 1,000 questions on one
core and on the pool, and for every question of the whole searches (section 31).

- **A tenth of the words step** at the mean on one core and on the pool, a little more at the median, and most for
  the longest questions. Against the yardstick of section 23 the comparison is taken again with all sizes (#781).

## 33. Pages read on the processor

Measured on the reference machine on 2026-12-31 with a release build of the change of #283: a home set up for the
processor, the four reading packages laid where setup brings them, no other model set. The first pages of the three
public test files, each kind in a sync of its own, one run a kind; other work used about four of the processor's
threads meanwhile. The loads of the models are in the times: for the maths pages the reading model stood after 28 s.

| Kind | Pages | The sync | A page | Memory at most |
|---|---|---|---|---|
| Plain text, 25 lines | 4 | 9.0 s | 2.3 s | 0.5 GB |
| Small print, about 290 lines | 2 | 53.7 s | 26.9 s | 4.4 GB |
| Maths, four display formulas and a chart | 2 | 298.7 s | 149 s | 8.6 GB |

- **A card reads these pages 30 to 450 times as fast** (13.9, 3.3 and 3.0 pages a second through the engine, section
  17 and #224). So on the processor a folder of plain scans is read in minutes, and one of formulas and charts in
  hours: a hundred such pages take about four hours.
- **The reading runs on one thread.** The worker hands the processor's threads to the sessions that embed and rank
  only; the layout, the lines, the reading and the describing model run on one. With every thread, in a copy of the
  code that was not kept, the two maths pages took 152.6 s in place of 298.7, the small print the same 53 s, and the
  plain pages 11.7 s in place of 9.0; the texts were the same. How many threads a model gets on the processor is to be
  measured as its width is (#773).

## 34. Why a page model ended on the processor beside an idle card

Found on the reference machine on 2026-12-31, while the first part of #773 was measured, and mended on 2027-01-01. The
simulation is a test of the planner on its simulated machines; the capture on the card and the ordinary syncs are of
release builds through the engine. The numbers are indications.

Two of 30 syncs of the 70 pages in a row took 160 s and at least 144 s where 51 s were usual: the layout model lay on
the processor, and the two decoders lay idle on the card. Two rules of the planner make that together.

**How it gets there.** A model that had to leave a card for lack of memory is asked for next with the card to itself: it
is priced at all that the card can give. That price is renewed only while nothing loads or leaves there, since the
memory in motion is counted twice until it has settled. So while another model moves, the price is either not set yet or
a little above the room as it reads then, and the plan took both for "no card can take it". Caught on the reference
card, with another program taking and giving back .3 to 2.0 GB, in one of 30 syncs of 24 pages:

| Seconds | What the planner saw and ordered |
|---|---|
| 0 | The reading model leaves the card, .30 GB short; its price is then the whole room, 21.34 and later 20.97 GB |
| 10.22 | New work for it; the describing model is ordered to leave to make room; the room reads 20.97 GB |
| 10.26 | While that one leaves the room reads 19.59 GB: the reading model is loaded on the processor |
| 10.99 | The card has settled at 17.26 GB, so has the price: the same model is loaded on the card as well |

**Simulated:** one card of 24 GB, a layout, a reading and a describing model of 3.3, 8.4 and 8.4 GB, streams of 70 pages
that feed the decoders, other programs holding .5 to 3.2 GB; 30 seeds of six streams a row. The rule now: a card is a
model's place also where the model would fit once the card has settled as it stands.

| Other programs move | Loads on the processor, before | after | Mean stream, before | after | Longest, before | after | Loads that leave less than a tenth free, before | after |
|---|---|---|---|---|---|---|---|---|
| about every second, up to 3.2 GB | 68 of 1,106 | 0 | 105 s | 78 s | 842 s | 109 s | 5.4 % | 8.5 % |
| about every 20 s, up to 3.2 GB | 15 of 937 | 0 | 80 s | 74 s | 864 s | 104 s | 1.6 % | 1.5 % |
| about every 5 s, up to 2.4 GB | 73 of 1,007 | 0 | 110 s | 79 s | 846 s | 119 s | 6.6 % | 13.6 % |
| about every 20 s, up to 2.4 GB | 14 of 847 | 0 | 76 s | 73 s | 186 s | 115 s | 2.0 % | 2.4 % |
| about every 20 s, up to 1.7 GB | 0 of 546 | 0 | 69 s | 69 s | 77 s | 77 s | 0 % | 0 % |

The loads that leave less than a tenth free all follow from a weight that was learned up to .7 GB too small, since
another program gave memory back while the model was weighed; there are more of them where the card does all the
loading. That is open.

**Why it stays there, which is open.** A model on the processor beside a card that it must have to itself goes on
reading there. What it reads feeds the decoders, so one of them has work at any moment, a few crops of it weigh more
than fifty pages that wait, and neither leaves. Simulated, it lay there for up to 184 s before the change, and for up to
185 s after it where a load on the card had failed first, which is the only way that is left into it. A call that the
processor has begun is ended there also once the card holds the model.

**Ordinary syncs on the reference card**, 16 of the 70 pages in a row for each build, nothing unusual beside them: 46 to
66 s before the change of the planner (median 56) and 43 to 57 s after it (median 48). No model lay on the processor in
either series, so they show that nothing got worse, and do not confirm the change: the fault is rare. Tests ran on the
processor during the first syncs of the first series, so the two medians are no comparison.

The two open points, the model that stays on the processor and the weight learned too small, are held on #773 for its
second part.

## 35. What a page's text owes to the pages read beside it

Measured on the reference machine on 2026-12-31 with a release build of v4 at 06a198fe, the four reading models on
their built engines, by a program that calls the worker's own parts (a control: one page a call gives the same
regions and line texts as the worker's own call on every page). Two sets of public pages: 70 different pages of a public
benchmark in seven kinds (articles with maths, headers and footers, tiny print, columns, old scans, old scans with
maths, tables), and the 48 pages of the three kinds the speed is measured with, which are 16 near copies of three
pages. Another text means a difference of one character or more. Not timed.

**One way of reading is exact.** Pages read twice in one and the same way give the same text to the letter: one page a
call with its lines, a page's crops together, each crop alone.

| 70 different pages, against each page read alone | In turn | Shuffled once | Shuffled anew |
|---|---|---|---|
| Layout, 8 pages a launch (the last one 6): pages with another label, order or corner in any bit | 0 | 0 | 0 |
| Lines of 8 pages in common runs of the recogniser: pages with another line text | 13 | 16 | 12 |
| Crops of all pages mixed on the decoders' seats, as a sync does today: pages with another text | 5 | 3 | 4 |
| All three in company: pages with another text | 14 | 14 | 15 |
| Characters edited then, of 245,705 | 286 | 77 | 45 |

- **On the 48 pages** the same: the layout 0 pages, the lines 14, 15 and 17, the decoders as today 8 each time, all
  three 22, 23 and 25.
- **What differs.** Of a line: one to five characters a page, a stop, a dash, a blank or one letter, mostly on old
  scans that are hard to read. Of a decoder: another wording in the description of a picture (up to 212 characters),
  one limit of an integral there or not, single numbers read off a chart.
- **What it does to quality:** nothing that can be measured. The benchmark's 422 checks of these pages pass alike,
  59.1% of them, in every way of reading (by a simplified scorer, for comparison here only).
- **A sync of today is not exact either.** Nine syncs of the 70 pages through the engine, each in a fresh home: any two
  of them differ on 0 to 5 pages, 3 at the median (median 218 characters in all, at most 1,280). Crops of several pages
  share the decoders' seats already, and which ones meet follows the moment; that this is what moves the pages is
  inferred, not traced.

**The layout is not exact at every width.** Eight pages a launch changed nothing, but a sync that takes whatever waits
also makes launches of other widths, and the built engine answers four pages at once with other numbers. Each width over
all pages in order, against each page by itself (which gives the same numbers every time):

| Pages a launch | 70 different pages: any bit | regions found | reading order | 48 pages: any bit | regions found | reading order |
|---|---|---|---|---|---|---|
| 2, 3, 5, 7, 8 | 0 | 0 | 0 | 0 | 0 | 0 |
| 4 | 68 | 2 | 2 | 48 | 5 | 5 |
| 6 | 4 | 0 | 0 | 0 | 0 | 0 |

Through the engine, with launches of whatever waited, a page of two columns came out with its blocks in another order in
two of three syncs. So the layout of a page is found by itself, as its lines are. With that, any two of eight syncs
after the change differ on 0 to 3 of the 70 pages (1 at the median, at most 2,362 characters, in one long table), and a
sync before the change and one after it on 2 to 6 (4 at the median, 72 pairs). The benchmark's checks pass 58.9 or 59.1
% in each of the nine syncs before and the eight after.

Taken again on 2027-01-01 with the change as it landed: two syncs before it read the 70 pages alike; three after it
differ from one another on 1 to 3 pages, by 1 to 1,485 characters, 1,475 of them in one table, and from those before on
3 to 6 pages, by 201 to 1,686 of 255,949 characters. No page came out empty.

**The cause in the lines is the padding, not the company.** Of 6,104 strips, 56 read differently alone than in their
page's run; padded alone to that run's width, none does, and neither does the order of the rows change one. So a
strip's text depends on the width its run is padded to, which its widest neighbour sets, as a ranking score did
(section 26). Two ways keep a strip's text free of other pages:

| Way | Pages with another text through company | Runs of the recogniser for the 70 pages |
|---|---|---|
| A page's lines in runs of their own, as today | 0 | 736 |
| Lines of 8 pages in common runs | 12 to 16 | 679 to 681 |
| Lines of 8 pages in common runs, each strip padded to its own width rounded up to 128 dots | 0 | 765 to 770 |

- The third way reads 12 of the 70 pages differently from today, once, by 16 characters in all.
- Common runs save 8% of the runs (7% on the 48 pages), so there is little to win by mixing the lines of pages.
- This corrects section 17, which says that how the lines are grouped into runs changes no letter: on the 19 pages
  looked at there it did not.

**The decoders** cannot be freed that way. A text moves already where each crop's picture and prompt run by themselves
and only the steps are shared (with two seats in use, 2 of 110 crops of the reading model and 9 of 44 of the
describing model; with sixteen, none of the 110), and two pictures of one page are enough for it: 3 of the 70 pages
read differently when each of their crops is read alone. Reading each crop alone would make a text exact and give up
the seats.

**The sentence of section 17**, "how the lines are grouped into runs changes no letter, so the six lines are what two
builds of one engine differ by", reads corrected: "how the lines of a page are grouped into runs changed no letter on
these 19 pages; on 70 different ones it does on 12 to 16, since a line's text depends on the width its run is padded to
(section 35), so a page's lines run by themselves. The six lines may come from the widths of the runs as well as from
the two builds."

## 36. What pages ahead of need buy

Measured on the reference machine through the engine, release builds, each run in a fresh home, the models loaded by a
sync of other pages directly before, the builds in turn. Pages a second by the engine's own time, the median, in
brackets the lowest and highest. The numbers are indications.

**Before and after**, on 2027-01-01: the change as it landed against v4 at 9adeaf43, four runs a cell, nothing else on
the machine.

| | Plain text (16 pages) | Small print (16) | Maths (16) | 70 different pages |
|---|---|---|---|---|
| Before | 14.5 (14.1-15.0) | 3.16 (3.05-3.18) | 3.07 (3.05-3.17) | 1.33 (1.30-1.40) |
| After | 19.9 (18.9-20.3) | 4.31 (4.26-4.34) | 3.75 (3.71-3.87) | 1.54 (1.52-1.55) |
| Processor before a run | 1.3-4.9 % | 1.5-8.9 % | 2.0-7.6 % | 1.8-7.2 % |
| Card during the runs, before and after | 2,565 MHz, 12 and 16 % busy | 2,659-2,730 MHz, 35 and 49 % | 2,708-2,714 MHz, 50 and 60 % | 2,711-2,715 MHz, 56 and 66 % |

The card stood at 0 % before every run.

- **An earlier series** of 2026-12-31, eight runs a cell, of a build before the last mends against v4 at 06a198fe, gave
  14.3 and 18.8, 3.20 and 4.29, 3.14 and 3.78, 1.38 and 1.50. On the 70 pages the four models nearly fill the card, and
  in 5 of its 8 runs before and 4 of its 8 after a model left amid the sync and was loaded again: with such a load it
  was 1.30 to 1.39 before and 1.35 to 1.46 after, without one 1.47 to 1.49 before and 1.54 to 1.66 after.
- **Sixteen syncs of the 70 pages in a row** with the change, on 2027-01-01: 42.6 to 54.5 s, 50.3 at the median. None
  stalled: the engine's status and the card's own reading, asked every half second, answered within .7 s throughout.
- **A search beside the pages** is neither mended nor made worse by this. While the 70 pages are read, 68 of 279
  searches took longer than 400 ms before and 45 of 298 after (two rounds each, a search every quarter second; alone
  they take 7 to 18 ms at the median), because the model of a search is put out of the card for the pages and loaded
  again for the next search. That is #796.

**By part.** A series of 2026-12-31, in which the layout of up to eight pages shared a launch; each row takes one part
out of the whole. The processor stood at 0.8 to 7.3 % before each run; four runs of plain text that began above 8 % are
left out. Three to four runs a cell for the three kinds.

| Build | Plain text | Small print | Maths | 70 different pages (runs) |
|---|---|---|---|---|
| Before | 14.4 (14.3-15.0) | 3.26 (2.98-3.28) | 3.12 (3.08-3.17) | 1.38 (3) |
| The whole | 19.5 (16.6-19.6) | 4.39 (4.12-4.44) | 3.79 (3.75-3.93) | 1.70 (3) |
| without pages ahead of need: one page at a time in the worker | 14.3 (13.9-14.6) | 2.79 (2.59-2.87) | 3.49 (3.45-3.54) | 1.52 (2) |
| with one thread that prepares pictures, not one a core | 19.9 (19.6-19.9) | 4.17 (3.95-4.22) | 2.80 (2.76-2.83) | 1.54 (1) |
| with one page a turn of the layout | 18.8 (15.7-20.6) | 4.29 (4.06-4.37) | 3.84 (3.79-3.86) | 1.55 (2) |
| without fitting a crop on its thread | 19.3 (13.8-20.0) | 4.38 (4.33-4.50) | 3.50 (3.38-3.67) | 1.69 (1) |
| with a copy of a picture wherever one is handed on | 18.6 (16.0-19.9) | 4.36 (4.21-4.73) | 3.87 (3.82-3.96) | 1.70 (1) |

- **Pages ahead of need** are the gain on plain text and small print. Taken away alone they cost more than they brought
  on small print, since a page now takes several turns, and each would then wait for the next page.
- **A thread a core** is worth 1.0 page a second on maths, whose crops take 30 ms a page to bring to size, and nothing
  on plain text, where one thread keeps up with the one process that draws the pages, at 39 ms a page.
- **Fitting crops on those threads** is worth .3 on maths and nothing elsewhere.
- **Sharing a picture instead of copying it** buys nothing that can be measured.
- **Several pages a turn of the layout** buy nothing that can be measured. Up to eight a turn, each in a launch of its
  own, against one a turn, in one series: 18.6 and 18.7, 4.25 and 4.29, 3.82 and 3.85, 1.55 and 1.54 (4, 4, 4 and 5 runs
  each). But a search would wait behind some 60 ms of such a turn where it waits behind 8 now. So a turn takes one page.
- **A shared launch of the layout** takes 3 ms a page where a launch of its own takes 5, which is .15 s over the 70
  pages. The earlier series was faster on them than the later one by far more than that, and its texts differed, so its
  1.70 is no measure of the launch; what made the difference was not found.

**The first page beside many notes.** 16 scans in a folder of 30,000 notes, seconds until the first page is read:

| | Four rounds | Processor before |
|---|---|---|
| Reading begins with the next publish, as before | 4.2, 6.3, 3.7, 3.6 | 6.7-10.6 % |
| Reading begins with the first page that waits | 2.3, 2.4, 2.2, 2.3 | 2.8-9.7 % |

It buys no page a second. In a small folder the first publish comes at once either way.

**Where the time of the 70 pages goes.** In six syncs looked at every half second, 42 pages were done after 12 to 22 s;
then for 9 to 11 s no page was finished in any of them, before or after the change, while the decoders wrote; the last
five pages took 6 to 7 s in five of the six. So this set measures the longest texts of the decoders more than the flow
of the pages.

## 37. Why a search was slow while scanned pages were read

Found on the reference machine on 2027-01-01, while the first part of #773 was measured, and mended the same day in
three steps (#796). The simulation is a test of the planner on its simulated machines. The measurements are of release
builds through the engine on a quiet machine: a search every quarter second beside the sync of the 70 different pages,
until the sync has ended. The numbers are indications.

**The fault.** In five rounds of nine, up to a quarter of the searches took over 400 ms, some over 3 s, and a sync took
up to 102 s where 50 were usual. Three rules of the planner made that together:

1. A stay did not count against work. Between two searches nothing waits for the model of search, so it was the first
   to leave when a page model wanted its room. The next search loaded it again, which takes seconds, and put a page
   model out for it, which then came back the same way.
2. A search's claim put out a model at work although its own load was then still refused, since another model was
   loading: a model left and nothing came in.
3. Where a model has several sizes, the model of search was loaded anew only to change its size for a sync's work.

**The rule,** decided by the owner on 2027-01-01: a search goes before a sync. Within its stay a model of search is not
put out for a sync's work, on any device; work that cannot lie beside it waits, and the status says so
([engine.md](engine.md) 5, Stays).

**Step one** kept the model only against work that fits beside it, and let it go for other work once the last search
was longer ago than a load takes. Where a card holds the models side by side that is the same as the rule. On a card of
8 GB, where a decoder never fits beside the model of search, it left as many searches waiting for a load as before (44
of 62 against 22 of 36 with a search every 10 s) and made the sync slower (110 s against 61 s). So the plain rule was
taken.

**Step two,** the plain rule, stalled on the reference card: in two rounds of three the sync had not ended after 8 and
after 20 minutes, while the searches went on. The cause is the rule of section 34 that asks a model which left a short
card for the card to itself, and prices it at all that the card can give. Beside a model that a stay keeps, that price
never fits, and searches that never pause renew the stay.

**Step three:** what a stay keeps counts, for a model that serves no search, as the memory of another program. The marks
of section 34 then work as they did, on a card that is smaller by the kept model: a page model comes back beside it
after a shortage, and is noted as too large only where it was short beside that one alone. Three more ways to wait
without end showed in the simulation and were closed with it:

- A load refused beside the kept model was asked for again at once and refused again. It is now asked for alone beside
  the kept model, and only a second refusal in a row makes it need more memory than was free.
- A weight learned too small, the open point of section 34, let an idle model lie where waiting work would have fitted
  had it weighed what it was told. Such a model now leaves also during a sync. Without that, 26 of 8,000 simulated
  syncs did not end.
- A shortage put out the model of search while a page model was still landing, and the search then waited for a load.
  It now stays until the page model has had its first call.

**Rejected:** a stay that holds every copy of the model (two cards of 8 GB: a sync of 248 s instead of 40 s); holding
the model for a load time and some seconds more (a small card then idles while pages wait); only lowering the price of a
model that is asked for alone (one that outgrows its price would load and leave without end); no longer asking for a
model alone (the loop of section 34 comes back).

**Simulated,** five seeds of 70 pages, searches for the first two minutes. Cold means the model was not ready when the
search came.

| Card, a search every | Cold searches: before | step one | now | Sync: before | step one | now |
|---|---|---|---|---|---|---|
| 24 GB, 250 ms | 126 of 435 | 0 | 0 | 60 s | 44 s | 44 s |
| Two of 8 GB, 250 ms | 76 of 417 | 0 | 0 | 36 s | 38 s | 38 s |
| Two of 8 GB, 10 s | 9 of 20 | 1 of 24 | 0 | 29 s | 32 s | 32 s |
| 8 GB, 250 ms | 598 of 768 | 0 | 0 | 161 s | 143 s | 442 s |
| 8 GB, 3 s | 182 of 203 | 68 of 196 | 0 | 160 s | 144 s | 439 s |
| 8 GB, 10 s | 22 of 36 | 43 of 61 | 0 | 61 s | 110 s | 433 s |
| 8 GB, 30 s | 5 of 10 | 10 of 15 | 0 | 44 s | 67 s | 432 s |

On the card of 8 GB the reading model goes on beside the model of search and the describing model waits until five
minutes after the last search: that is the price of the rule there, and it was chosen. A card of 16 GB with the large
models behaves as the one of 8 GB.

Searches that never pause while other programs take and give back memory, a search every quarter second:

| | Before | Step two | Now |
|---|---|---|---|
| The reference card's shape, 720 syncs: do not end within five minutes | 168 | 191 | 0 (longest 173 s) |
| The same: searches that wait for a load | 104,184 | 36 | 0 |
| Random cards of 24 GB, exact prices: do not end | 373 of 4,000 | 544 of 4,000 | 0 of 8,000 |
| Random cards of 24 GB, prices up to a quarter too small: do not end | | 1,224 of 4,000 | 0 of 8,000 |

Of the planner's properties over 13,300 simulated cells, 13 fail before and 2 now, both in cells without searches that
fail before as well. Two of them changed with the rule: the bound on waiting work and the one on an idle device now
except work that cannot lie beside the one kept copy while its stay lasts.

**Measured on the reference card,** three rounds a build in each series.

| Series | Build | Searches over 400 ms, by round | 95th percentile | Longest | Sync |
|---|---|---|---|---|---|
| First | Before | 2 of 183, 36 of 131, 27 of 129 | 109 ms, 2.84 s, 1.73 s | 558 ms, 2.99 s, 2.81 s | 55.7, 101.5, 74.7 s |
| | Step one | 1 of 157, 1 of 174, 0 of 186 | 103, 110, 104 ms | 453, 412, 266 ms | 47.6, 52.0, 55.9 s |
| Second | Before | 1 of 171, 1 of 177, 0 of 156 | 108, 110, 105 ms | 552, 438, 292 ms | 52.2, 53.6, 47.1 s |
| | Step two | 1 of 187, then no end twice | 110 ms | 514 ms | 56.8 s, over 20 minutes, over 8 minutes |
| Third | Before | 6 of 172, 5 of 172, 10 of 183 | 142, 171, 954 ms | 985 ms, 3.18 s, 2.25 s | 56.8, 59.0, 66.6 s |
| | Now | 0 of 187, 1 of 187, 0 of 171 | 107, 118, 101 ms | 369, 474, 299 ms | 56.7, 57.0, 51.4 s |
| | Now, eight rounds more | 4 of 1,479 | 104 to 132 ms | 508 ms | 47.3 to 60.7 s |

Before, over the nine rounds, 88 of 1,474 searches took over 400 ms, and the fault showed in five rounds of nine. Now,
over eleven rounds, it is 5 of 2,024, none over 508 ms, and every sync ended within 61 s. The builds before are v4 with
the first part of #773; "before" was measured anew in each series, since the fault comes and goes with what else holds
memory on the card. A search alone took 7 ms at the median throughout; beside the pages it takes about 50 ms, since it
shares the card with the page models.

**Open.** A load that the runtime refuses though the reading showed room, one in twenty in the simulation, left 5 of
1,000 syncs unended; the rule on refusals before the change has the same hole. Searches that overlap so that one is
always waiting let the planner order no load for a sync: that is the order of search before sync, and it was read in
the code, not simulated. Not run: Linux, and a machine with several cards.

## 38. Pages read through the RTX provider

Measured on the reference machine on 2027-01-01 and 2027-01-02 for #802, with release builds through the engine on a
quiet machine, the builds in turn: a set of each of three kinds of page, and 70 different pages. The numbers are
indications.

**The question.** Without TensorRT engines the models that read pages ran on the processor: two seconds for a page of
plain text and minutes for one of formulas (section 33). NVIDIA's RTX provider prepares a model on the user's machine in
minutes and needs no engine built for each GPU.

**What equal results take.** The provider compiles for each new shape of a call, so shapes are rounded up on a ladder:
lengths to 128, patches to 256, rows to powers of two. And it computes in whole 32-bit floats only where its process was
started that way, which an engine refuses: so these workers stand apart from those on engines ([engine.md](engine.md)
4).

**Speed and memory.** Pages a second over five rounds of two builds; the memory is the most the card held:

| Pages | v4 on engines | The change on engines | Through the provider | Memory: engines, provider |
|---|---|---|---|---|
| Plain text | 19.7 to 20.4 | 19.5 to 20.3 | 17.3 to 18.9 | 3.5 GB, 1.0 GB |
| Small print | 4.20 to 4.42 | 4.23 to 4.38 | 3.61 to 3.75 | 10.7 GB, 5.9 GB |
| Maths | 3.63 to 3.94 | 3.72 to 3.94 | 3.18 to 3.32 | 12.0 to 12.3 GB, 5.5 GB |
| 70 different pages | 1.33 to 1.54 | 1.43 to 1.67 | 1.49 to 2.13 | 21.2 to 22.5 GB, 12.8 to 13.6 GB |

The engine route is as it was. Through the provider one kind of page is read at 84 to 93 % of the engines' speed, and
mixed pages as fast or faster: all four models lie on the card together, where the engines fill it and give way to each
other.

**The texts.** Against the engines' texts, which are computed in 16-bit floats: on the maths pages no text line of 193
and no formula of 64 differs, and 79 of 304 rows of tables and charts; on the 70 pages 147 of 4,808 text lines, 10 of
128 formulas and 56 of 266 rows. Two runs on one route differ as well: in 0 to 2 of 71 files through the provider, in up
to 3 on engines. Which route is nearer the page was not measured (#804).

**A search beside it,** every quarter second beside the sync of the 70 pages, the model of search loaded throughout. In
the first build 8 of 267 searches took over 400 ms, 2.9 to 10.7 s each, all of it in the question's own model call; on
engines 3 of 393, the slowest .55 s. The cause: the provider compiles inside the call that first meets a shape, for
seconds, a device has one call or turn in hand, and the search waited behind it. A compile does not disturb another
process on the card: a fixed call of the embedding engine every 15 ms took 3.2 ms in the median and 6.1 ms at most
alone, and 3.1 and 7.8 ms beside a page model's compile (7,155 calls). Compiling every shape ahead is no way out for
these models: a sync of the 70 pages compiles for about 140 s where nothing is compiled, and a later sync of the same
pages still met two new shapes, since pages are grouped differently each time.

**The mend:** a call or turn that meets a shape its session has not run stands aside. The worker says so, the agent
frees the device for a search and for other models, and the worker says when it is back ([engine.md](engine.md) 5,
Order). With it, in four rounds, none of 427 searches took over 400 ms: the slowest 178 ms, the median 46 to 55 ms. On
engines in the same sitting it was 1 of 354, at 478 ms. The sync beside the searches took 30 to 34 s through the
provider and 49 to 58 s on engines. With nothing compiled, one round: none of 143, and the sync took 42 s.

**Open.** A search for a page model whose own worker compiles still waits; for the models that embed and rank that ended
with section 39. The first reading on a GPU prepares each model, which takes minutes. Not tried: Linux, a second card,
a real update of the driver.

## 39. The models that embed and rank on the RTX provider

Measured on the reference machine on 2027-01-02 for #809, with release builds on a reference GPU of 24 GB, on a quiet
machine, the routes in turn. The numbers are indications.

**The question.** NVIDIA's RTX provider became the one route on a GPU (decided on 2027-01-02, #804). It stood at about
half the engines' speed in a sync, 107 to 109 s against 57 s for 100,394 passages, and a search could wait seconds
behind a call that compiled.

**Where the time went and what was changed.**

- A call of another length than the one before costs about 2.5 ms more on the processor's side. So calls are cut at a
  ladder of lengths, and a sync sends them in runs of one length for 250 ms.
- The size of a call had stayed at 1,024 tokens, since a call that compiled was counted in the comparison of sizes.
- Every shape of a closed set is now compiled at the first load: 143 shapes for the model that embeds, 16 for the one
  that ranks. The first load of both took 90.7 s and left 1.34 GB beside the packages; later loads take 6.9 s.
- Searches have a session of their own (676 MiB), and ranking has two.
- The packer writes a graph whose four products are fed apart.

**Measured.**

| | RTX provider | TensorRT engine |
|---|---|---|
| Sync of 100,394 passages, package as published | 59.8 s | 56.9 s (57.1 s before the change) |
| The same, graph with its four products fed apart | 57.9 s | |
| GPU memory above idle, the model that embeds | 1,822 MiB | 4,628 MiB |
| GPU memory, both models | 3,180 MiB | 5,404 MiB |
| A search beside a sync (169 searches): median, 95 %, slowest | 26.3, 32.8, 76.7 ms | |
| Its model call: median, 95 %, slowest | 5.7, 8.0, 42.2 ms | |
| A search while the model is prepared for the first time (357 searches; it answers by words): median, 95 %, slowest | 17.2, 30.6, 65.0 ms | |
| Ranking of a question, 5 phrasings: the ranking step, two runs | 62.4, 59.1 ms | 56.8, 53.0 ms |
| The whole search, 5 phrasings | 95.7, 95.8 ms | 91.5, 89.6 ms |
| Ranking, 20 phrasings | 62.3, 60.7 ms | 56.5, 55.2 ms |
| The whole search, 20 phrasings | 152.6, 142.4 ms | 140.4, 136.8 ms |

The first sync with nothing compiled took 109.3 s.

Runs of the build before the last mends showed the rest. Encoding 5 phrasings took 1.8 ms against 3.7 ms on the engine,
and 20 phrasings 3.6 ms against 4.4 ms. Ranking a question with one phrasing is slower on the provider: 21.3 and 19.2 ms
against 17.0 and 15.2 ms, the whole search 35.1 and 30.7 ms against 36.7 and 35.9 ms. Vectors have a mean cosine of
.999990 to those in 32-bit floats.

**Faults found before it landed, and mended.**

- A search could come back unranked after the ranking model moved to a form of fewer rows.
- A search could wait though it could run.
- A price said that a model was prepared where the worker would prepare it anew.
- A place was released before its sessions had written their kernels.
- A search that was lost with its worker did not run alone when it was sent again.

**Open.** Not tried: Linux, a second GPU, a small GPU, a real update of the driver, and a GPU with one model on the
provider and one on an engine. The time that preparing a page model takes is guessed, not measured (#804).
