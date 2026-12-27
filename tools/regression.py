"""Run after build_firmware.py. Compare linker spans with local RC9.14."""
import json
from firmware_metrics import ROOT, report

BASE = {'left': (563572, 95352), 'right': (389884, 67192), 'dongle': (310036, 57304)}
LIMIT = (49152, 8192)


def compare(metrics):
    result = {}
    for role, (flash, ram) in BASE.items():
        current = metrics["roles"][role]
        df = current["flash"]["address_span_bytes"] - flash
        dr = current["ram"]["static_address_span_bytes"] - ram
        result[role] = dict(flash_delta=df, static_ram_delta=dr,
                            within_budget=df <= LIMIT[0] and dr <= LIMIT[1],
                            elf_sha256=current["elf_sha256"])
    return result


if __name__ == "__main__":
    data = report(ROOT/"build/target/thumbv7em-none-eabihf/release",
                  ROOT/"firmware/memory.x", "arm-none-eabi-size")
    rows = compare(data)
    print(json.dumps(dict(baseline="RC9.14", allowed_growth_bytes=dict(
        flash=LIMIT[0], static_ram=LIMIT[1]), roles=rows), indent=2))
    raise SystemExit(int(any(not r["within_budget"] for r in rows.values())))
