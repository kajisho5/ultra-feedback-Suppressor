"""書き出した候補から学習し、src/judge.bin と、テスト用の答え tests/judge.bin を作る。

使い方: python fit.py <候補のフォルダ> <学習用の名前,...> <評価用の名前,...>
1件は「クリップ、追跡、時刻、正解、ビン、経過時間、入力7、入力18×32」のf32が589個。
"""
import sys

import numpy as np
import torch
import torch.nn as nn

ROWS, SPAN, FACTS, EPOCHS = 18, 32, 7, 25
WIDE = 6 + FACTS + ROWS * SPAN
torch.manual_seed(1)


def load(names):
    parts = []
    for k, name in enumerate(names.split(',')):
        a = np.fromfile(f'{sys.argv[1]}/{name}.bin', '<f4').reshape(-1, WIDE).copy()
        a[:, 0] += k * 100000
        parts.append(a)
    return np.concatenate(parts)


class Net(nn.Module):
    def __init__(self):
        super().__init__()
        self.a, self.b = nn.Conv1d(ROWS, 12, 5, 2), nn.Conv1d(12, 12, 5, 2)
        self.c, self.d, self.drop = nn.Linear(12 * 5 + FACTS, 16), nn.Linear(16, 1), nn.Dropout(.1)

    def forward(self, patch, facts):
        h = torch.relu(self.b(torch.relu(self.a(patch))))
        return self.d(torch.relu(self.drop(self.c(torch.cat([h.flatten(1), facts], 1)))))[:, 0]


def split(a):
    return torch.from_numpy(a[:, 6 + FACTS:].reshape(-1, ROWS, SPAN)), torch.from_numpy(a[:, 6:6 + FACTS]), torch.from_numpy(a[:, 3])


def score(net, a):
    net.eval()
    with torch.no_grad():
        return torch.cat([net(*split(part)[:2]) for part in np.array_split(a, len(a) // 20000 + 1)]).numpy()


if __name__ == '__main__':
    a, b = load(sys.argv[2]), load(sys.argv[3])
    patch, facts, right = split(a)
    howls = int(right.sum())
    # ハウリングとそれ以外の重みを同じにする
    weight = torch.where(right > 0, .5 / howls, .5 / (len(a) - howls)).float() * len(a)
    net = Net()
    opt = torch.optim.AdamW(net.parameters(), 3e-3, weight_decay=1e-3)
    plan = torch.optim.lr_scheduler.OneCycleLR(opt, 4e-3, total_steps=EPOCHS * (len(a) // 1024 + 1))
    for _ in range(EPOCHS):
        for i in torch.randperm(len(a)).split(1024):
            loss = (nn.functional.binary_cross_entropy_with_logits(net(patch[i], facts[i]), right[i], reduction='none') * weight[i]).mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
            plan.step()
    s = score(net, b)
    print(f'学習 {len(a)}件（ハウリング{howls}件）、評価 {len(b)}件')
    for part in (.95, .9, .8):
        edge = np.quantile(s[b[:, 3] > 0], 1 - part)
        print(f'ハウリングの{part:.0%}を拾う境目 {edge:.2f}：ほかの音の{(s[b[:, 3] == 0] > edge).mean():.1%}が残る')
    state = net.state_dict()
    np.concatenate([state[k].numpy().ravel() for k in ('a.weight', 'a.bias', 'b.weight', 'b.bias', 'c.weight', 'c.bias', 'd.weight', 'd.bias')]).astype('<f4').tofile('src/judge.bin')
    some = b[np.linspace(0, len(b) - 1, 8).astype(int)]
    np.concatenate([some[:, 6 + FACTS:], some[:, 6:6 + FACTS], score(net, some)[:, None]], 1).astype('<f4').tofile('tests/judge.bin')
