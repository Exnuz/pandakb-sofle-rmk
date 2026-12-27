"""Run after build_firmware.py. Compare linker spans with local RC9.14."""
import json
from firmware_metrics import ROOT, report

BASE = {'left': (563572, 95352), 'right': (389884, 67192), 'dongle': (310036, 57304)}
LIMIT = (49152, 8192)
# Same pinned release toolchain. Catch incremental growth even on the roles
# with substantial headroom in the long-term RC9.14 budget.
PREVIOUS = {'left': (594332, 98360), 'right': (409900, 69768), 'dongle': (312748, 57920)}
STEP = (12288, 2048)
RC953 = {'left': (533316, 100360), 'right': (362324, 70136), 'dongle': (273628, 57384)}
STEP953 = (12288, 1024)


def compare(metrics):
    result = {}
    for role, (flash, ram) in BASE.items():
        current = metrics["roles"][role]
        df = current["flash"]["address_span_bytes"] - flash
        dr = current["ram"]["static_address_span_bytes"] - ram
        sf = flash + df - PREVIOUS[role][0]
        sr = ram + dr - PREVIOUS[role][1]
        ref_flash, ref_ram = RC953[role]
        nf, nr = flash + df - ref_flash, ram + dr - ref_ram
        result[role] = dict(since_rc953=dict(flash=nf, static_ram=nr),
                            flash_delta=df, static_ram_delta=dr,
                            since_rc926=dict(flash=sf, static_ram=sr),
                            within_budget=df <= LIMIT[0] and dr <= LIMIT[1] and sf <= STEP[0] and sr <= STEP[1]
                            and nf <= STEP953[0] and nr <= STEP953[1],
                            elf_sha256=current["elf_sha256"])
    return result


if __name__ == "__main__":
    data = report(ROOT/"build/target/thumbv7em-none-eabihf/release",
                  ROOT/"firmware/memory.x", "arm-none-eabi-size")
    rows = compare(data)
    print(json.dumps(dict(baseline="RC9.14", step_limit_rc953=dict(flash=STEP953[0], static_ram=STEP953[1]), step_limit_rc926=dict(flash=STEP[0], static_ram=STEP[1]), allowed_growth_bytes=dict(
        flash=LIMIT[0], static_ram=LIMIT[1]), roles=rows), indent=2))
    raise SystemExit(int(any(not r["within_budget"] for r in rows.values())))
