import pytest
from pydantic import ValidationError

from wafertwin.core import EventBus, ProductSpec, SimEvent, fab_uri, read_jsonl, registry, write_jsonl
from wafertwin.core.ids import usd_name


def test_schema_rejects_unknown_fields():
    with pytest.raises(ValidationError):
        ProductSpec(id="p", name="x", route_id="r", wafer_starts_per_month=100, colour="red")


def test_event_bus_and_jsonl_roundtrip(tmp_path):
    seen = []
    bus = EventBus()
    bus.subscribe("*", seen.append)
    ev = SimEvent(t=1.5, kind="track_in", lot_id="L1", tool_id="ETCH-01")
    bus.publish(ev)
    assert seen == [ev]
    write_jsonl(seen, tmp_path / "e.jsonl")
    assert list(read_jsonl(tmp_path / "e.jsonl")) == [ev]


def test_ids():
    assert fab_uri("tool", "ETCH-01", "3") == "fab://tool/ETCH-01@3"
    assert usd_name("1-bay") == "_1_bay"


def test_registry_unknown_name_lists_options():
    registry.register("dispatchers", "noop", object())
    with pytest.raises(KeyError, match="noop"):
        registry.get("dispatchers", "missing")
