from collections.abc import Callable
from contextlib import AbstractContextManager
from pathlib import Path
from typing import Protocol, cast

from sentence_transformers import SentenceTransformer
from sentence_transformers.base.modules.router import Router
from sentence_transformers.sentence_transformer.modules import Pooling, StaticEmbedding, Transformer
from tokenizers import Tokenizer
from tokenizers.models import WordLevel
from tokenizers.pre_tokenizers import Whitespace
from transformers import (
    BertConfig,
    BertForSequenceClassification,
    BertModel,
    BertTokenizer,
    CLIPImageProcessor,
    LlavaProcessor,
)

from sift.late import late

WORDS = ("[PAD]", "[UNK]", "[CLS]", "[SEP]", "[MASK]", "dark", "matter", "halo", "models", "pruning", "skips", "ranges")
WIDTH = 16
POSITIONS = 64
SEED = 20261125
VOCABULARY = {word: at for at, word in enumerate(WORDS)}


class Saved(Protocol):
    def save_pretrained(self, folder: Path) -> object: ...


def saved(made: object) -> Saved:
    return cast("Saved", made)


def _config() -> BertConfig:
    return BertConfig(
        vocab_size=len(WORDS),
        hidden_size=WIDTH,
        num_hidden_layers=1,
        num_attention_heads=2,
        intermediate_size=32,
        max_position_embeddings=POSITIONS,
    )


def _vocabulary(folder: Path, longest: int = POSITIONS) -> Path:
    folder.mkdir(parents=True)
    saved(BertTokenizer(vocab=VOCABULARY, model_max_length=longest)).save_pretrained(folder)
    return folder


class _Random(Protocol):
    def fork_rng(self, devices: list[int]) -> AbstractContextManager[None]: ...

    def manual_seed(self, seed: int) -> object: ...


RANDOM = late("torch.random", _Random)


def seeded[T](make: Callable[[], T]) -> T:
    with RANDOM.fork_rng(devices=[]):
        RANDOM.manual_seed(SEED)
        return make()


def tiny_reranker(folder: Path) -> Path:
    made = _vocabulary(folder / "reranker")
    config = _config()
    config.num_labels = 1
    saved(seeded(lambda: BertForSequenceClassification(config))).save_pretrained(made)
    return made


def tiny_model(folder: Path) -> Path:
    raw, made = _vocabulary(folder / "raw"), folder / "tiny"
    saved(seeded(lambda: BertModel(_config()))).save_pretrained(raw)
    SentenceTransformer(modules=[Transformer(str(raw), max_seq_length=32), Pooling(WIDTH)]).save(str(made))
    return made


def tiny_models(folder: Path) -> Path:
    tiny_reranker(folder)
    return tiny_model(folder)


def tiny_static(folder: Path) -> Path:
    tokenizer = Tokenizer(WordLevel(VOCABULARY, "[UNK]"))
    tokenizer.pre_tokenizer = Whitespace()
    made = folder / "static"
    seeded(lambda: SentenceTransformer(modules=[StaticEmbedding(tokenizer, embedding_dim=WIDTH)])).save(str(made))
    return made


def tiny_prompted(folder: Path, positions: int) -> Path:
    raw, made = _vocabulary(folder / f"prompted-raw-{positions}", positions), folder / f"prompted-{positions}"
    config = _config()
    config.max_position_embeddings = positions
    saved(seeded(lambda: BertModel(config))).save_pretrained(raw)
    model = SentenceTransformer(
        modules=[Transformer(str(raw), max_seq_length=positions), Pooling(WIDTH)],
        prompts={"query": "halo ", "document": "pruning "},
    )
    model.save(str(made))
    return made


def tiny_routed(folder: Path) -> Path:
    raw, made = _vocabulary(folder / "routed-raw", 2048), folder / "routed"
    config = _config()
    config.max_position_embeddings = 2048
    saved(seeded(lambda: BertModel(config))).save_pretrained(raw)
    tokenizer = Tokenizer(WordLevel(VOCABULARY, "[UNK]"))
    tokenizer.pre_tokenizer = Whitespace()
    router = seeded(
        lambda: Router.for_query_document(
            query_modules=[StaticEmbedding(tokenizer, embedding_dim=WIDTH)],
            document_modules=[Transformer(str(raw), max_seq_length=2048), Pooling(WIDTH)],
        )
    )
    SentenceTransformer(modules=[router]).save(str(made))
    return made


IMAGE = "<image>"


def tiny_multimodal(folder: Path) -> Path:
    raw, made = folder / "multimodal-raw", folder / "multimodal"
    raw.mkdir(parents=True)
    tokenizer = BertTokenizer(vocab=VOCABULARY, model_max_length=POSITIONS)
    _ = tokenizer.add_special_tokens({"additional_special_tokens": [IMAGE]})
    processor = LlavaProcessor(image_processor=CLIPImageProcessor(), tokenizer=tokenizer, image_token=IMAGE)
    saved(processor).save_pretrained(raw)
    saved(seeded(lambda: BertModel(_config()))).save_pretrained(raw)
    SentenceTransformer(modules=[Transformer(str(raw), max_seq_length=32), Pooling(WIDTH)]).save(str(made))
    return made
