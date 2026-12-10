"""Vergleich der Relevanzsortierung von Lamella (classic v1) mit ASReview ELAS u4 auf SYNERGY-Daten.

Aufruf (Python 3.12 mit `asreview>=3` und `synergy-dataset` in einer eigenen Umgebung):

    cargo build -p ort-core --release --example ranking_simulate
    synergy_dataset get -l -o daten -d Appenzeller-Herzog_2019 Wolters_2018 Bos_2018 Muthu_2020 Hall_2011
    python scripts/ranking-compare.py u4 ergebnis daten/*.csv   # u4 oder u5

1. Merkmale: Zahl der TF-IDF-Merkmale gleich?
2. Werte: Rangkorrelation der Werte nach denselben Entscheidungen (sklearn LinearSVC vs. Rust).
3. Simulation: WSS@95, Recall nach 10 %, Gesichtete bis 95 % / 100 %, je Lauf dieselben Starteinträge.
"""
import json, subprocess, sys, time
from pathlib import Path

import numpy as np
import pandas as pd
from scipy.stats import spearmanr

from asreview import Simulate
from asreview.learner import ActiveLearningCycle
from asreview.models.models import get_ai_config
from asreview.models.queriers import TopDown
from asreview.models.stoppers import IsFittable

SIM = str(Path(__file__).resolve().parent.parent / "target/release/examples/ranking_simulate")
MODEL = sys.argv[1]
OUT = Path(sys.argv[2])
OUT.mkdir(parents=True, exist_ok=True)
FILES = sys.argv[3:]
RUNS = 5


def metrics(order, labels):
    labels = np.asarray(labels)
    n, r = len(labels), labels.sum()
    hits = np.cumsum(labels[order])
    def needed(share):
        k = int(np.ceil(share * r))
        return int(np.argmax(hits >= k)) + 1
    n95 = needed(0.95)
    at10 = hits[min(len(hits), int(np.ceil(0.1 * n))) - 1] / r if len(hits) >= int(np.ceil(0.1 * n)) else 1.0
    return {"n95": n95, "n100": needed(1.0), "wss95": (n - n95) / n - 0.05, "recall10": float(at10)}


def asreview_order(df, labels, priors, seed):
    meta = get_ai_config(f"elas_{MODEL}")["value"]
    cycle = ActiveLearningCycle.from_meta(meta)
    try:
        cycle.classifier.set_params(random_state=seed)
    except Exception:
        pass
    sim = Simulate(df, labels, [ActiveLearningCycle(querier=TopDown(), stopper=IsFittable()), cycle],
                   print_progress=False)
    sim.label(priors)
    sim.review()
    return [int(i) for i in sim._results["record_id"]]


results = []
for f in FILES:
    df = pd.read_csv(f)
    df["title"] = df["title"].fillna("")
    df["abstract"] = df["abstract"].fillna("")
    labels = df["label_included"].astype(int).to_numpy()
    name = Path(f).stem
    data = OUT / f"{name}.json"
    data.write_text(json.dumps({"texts": (df["title"] + " " + df["abstract"]).tolist(), "labels": labels.tolist()}))

    # 1 + 2: Merkmale und Werte nach 1 Einschluss, 10 Ausschlüssen und 20 % der Einschlüsse
    rng = np.random.default_rng(7)
    inc, exc = np.flatnonzero(labels == 1), np.flatnonzero(labels == 0)
    given = {int(i): 1 for i in rng.choice(inc, max(1, len(inc) // 5), replace=False)}
    given.update({int(i): 0 for i in rng.choice(exc, 200, replace=False)})
    (OUT / "given.json").write_text(json.dumps({str(k): v for k, v in given.items()}))
    ours = json.loads(subprocess.run([SIM, str(data), "scores", str(OUT / "given.json"), "--classic", MODEL], capture_output=True,
                                     text=True, check=True).stdout)
    meta = get_ai_config(f"elas_{MODEL}")["value"]
    cycle = ActiveLearningCycle.from_meta(meta)
    X = cycle.transform(df)
    idx = np.array(list(given))
    y = np.array([given[i] for i in idx])
    cycle.fit(X[idx], y)
    theirs = cycle.classifier.decision_function(X) if hasattr(cycle.classifier, "decision_function") else None
    rho = spearmanr(ours["scores"], theirs).statistic
    unl = np.setdiff1d(np.arange(len(labels)), idx)
    top_o = set(unl[np.argsort(-np.asarray(ours["scores"])[unl])[:100]])
    top_t = set(unl[np.argsort(-theirs[unl])[:100]])
    print(f"{name}: n={len(labels)} incl={labels.sum()} Merkmale ours={ours['n_features']} "
          f"sklearn={X.shape[1]} spearman={rho:.4f} top100-overlap={len(top_o & top_t)}", flush=True)

    # 3: Simulation
    for run in range(RUNS):
        r = np.random.default_rng(1000 + run)
        priors = [int(r.choice(inc)), int(r.choice(exc))]
        t0 = time.time()
        o = json.loads(subprocess.run([SIM, str(data), str(priors[0]), str(priors[1]), str(run), "--classic", MODEL],
                                      capture_output=True, text=True, check=True).stdout)
        t1 = time.time()
        a = asreview_order(df, labels, priors, run)
        t2 = time.time()
        mo, ma = metrics(o, labels), metrics(a, labels)
        results.append({"dataset": name, "run": run, **{f"lamella_{k}": v for k, v in mo.items()},
                        **{f"asreview_{k}": v for k, v in ma.items()}, "t_lamella": t1 - t0, "t_asreview": t2 - t1})
        print(results[-1], flush=True)

pd.DataFrame(results).to_csv(OUT / "results.csv", index=False)
