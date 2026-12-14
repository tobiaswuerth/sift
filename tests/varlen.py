from typing import cast

import torch


def reference(*asked: object, **said: object) -> torch.Tensor:
    query, key, value, starts_q, starts_k = (cast("torch.Tensor", each) for each in asked[:5])
    longest_q, longest_k = asked[5:]
    scale, seqused_k = cast("float | None", said["scale"]), cast("torch.Tensor", said["seqused_k"])
    assert (longest_q, said["enable_gqa"], set(said)) == (1, True, {"scale", "enable_gqa", "seqused_k"})
    assert longest_k == int(starts_k[1] - starts_k[0])
    heads, dim = query.shape[1], query.shape[2]
    out = list[torch.Tensor]()
    for slot in range(len(starts_q) - 1):
        start, used = int(starts_k[slot]), int(seqused_k[slot])
        rows = query[int(starts_q[slot]) : int(starts_q[slot + 1])].transpose(0, 1)
        keys = key[start : start + used].transpose(0, 1).repeat_interleave(heads // key.shape[1], 0)
        values = value[start : start + used].transpose(0, 1).repeat_interleave(heads // value.shape[1], 0)
        weights = (rows @ keys.transpose(1, 2) * (dim**-0.5 if scale is None else scale)).softmax(-1)
        out.append((weights @ values).transpose(0, 1))
    return torch.cat(out)
