import pytest
import torch

from sift.api.errors import ModelUnavailableError
from sift.inference.accelerator import CPU, Device
from sift.inference.lent_ocr import BUSY, BUSY_REMEDY, IDLE_SECONDS, PAGES_A_REQUEST, LentOcr
from tests.ocr import GPU, FakeOcr

BUSY_GPU = Device("cpu", torch.float32, busy=True)


@pytest.mark.parametrize("device", [GPU, CPU])
def test_a_worker_loads_ocr_at_its_first_page_where_its_models_run_and_keeps_it(device: Device) -> None:
    ocr = FakeOcr(device)
    lent = LentOcr("1", lambda: ocr)
    assert [lent.pages_text([b"page"]), lent.pages_text([b"page", b"page"])] == [
        ["read page 1"],
        ["read page 1", "read page 2"],
    ]
    assert (ocr.loads, ocr.hidden, ocr.read) == (1, ["1"], [1, 2])


def test_a_gpu_too_full_refuses_the_page_and_loads_nothing_until_it_has_room() -> None:
    ocr = FakeOcr(BUSY_GPU, then=GPU)
    lent = LentOcr(None, lambda: ocr)
    with pytest.raises(ModelUnavailableError) as refused:
        lent.pages_text([b"page"])
    assert (refused.value.message, refused.value.remedy, ocr.loads) == (BUSY, BUSY_REMEDY, 0)
    assert (lent.pages_text([b"page"]), ocr.loads) == (["read page 1"], 1)


def test_ocr_unused_for_a_while_is_let_go_and_loaded_again_when_asked() -> None:
    now, ocr = [0.0], FakeOcr()
    lent = LentOcr(None, lambda: ocr, lambda: now[0])
    assert lent.release_idle() is False
    lent.pages_text([b"page"])
    now[0] = IDLE_SECONDS - 1
    assert (lent.release_idle(), ocr.let_go_of) == (False, [])
    now[0] = IDLE_SECONDS
    assert (lent.release_idle(), ocr.let_go_of) == (True, [GPU])
    assert lent.release_idle() is False
    lent.pages_text([b"page"])
    assert ocr.loads == 2


def test_a_page_ocr_failed_on_counts_as_use_all_the_same() -> None:
    now, ocr = [10 * IDLE_SECONDS], FakeOcr(full=True)
    lent = LentOcr(None, lambda: ocr, lambda: now[0])
    with pytest.raises(ModelUnavailableError):
        lent.pages_text([b"page"])
    assert (lent.release_idle(), ocr.loads, ocr.let_go_of) == (False, 1, [])


def test_ocr_counts_as_idle_from_the_last_page_it_read() -> None:
    now, ocr = [0.0], FakeOcr()
    lent = LentOcr(None, lambda: ocr, lambda: now[0])
    lent.pages_text([b"page"])
    now[0] = IDLE_SECONDS
    lent.pages_text([b"page"])
    now[0] = 2 * IDLE_SECONDS - 1
    assert (lent.release_idle(), ocr.let_go_of) == (False, [])


def test_ocr_reading_a_page_is_never_let_go_under_it() -> None:
    now, ocr, released = [0.0], FakeOcr(), list[bool]()
    lent = LentOcr(None, lambda: ocr, lambda: now[0])
    lent.pages_text([b"page"])
    now[0] = 10 * IDLE_SECONDS

    def let_go_while_reading(at: int) -> str:
        released.append(lent.release_idle())
        return f"read page {at + 1}"

    ocr.words = let_go_while_reading
    assert (lent.pages_text([b"page"]), released, ocr.let_go_of) == (["read page 1"], [False], [])


@pytest.mark.parametrize(
    "device, pages", [(GPU, PAGES_A_REQUEST), (Device("mps", torch.float32), PAGES_A_REQUEST), (CPU, 1)]
)
def test_a_worker_takes_many_pages_a_request_on_a_gpu_and_one_on_a_cpu_without_loading_ocr(
    device: Device, pages: int
) -> None:
    ocr = FakeOcr(device)
    assert (LentOcr("0", lambda: ocr).pages_a_request, ocr.hidden, ocr.loads) == (pages, ["0"], 0)
    assert PAGES_A_REQUEST == 32
