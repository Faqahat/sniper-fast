"""Stub: the study's cfg.py imports `rpc` for its on-line helper get_config(); the dbc1 report never goes on line."""


def rpc(*a, **k):
    raise RuntimeError("the dbc1 report makes no RPC calls")
