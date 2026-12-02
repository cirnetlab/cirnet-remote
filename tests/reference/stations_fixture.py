"""Serve a scripted loopback Hardware peer for the station-route corpus."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import json
import sys

import grpc
from google.protobuf.json_format import ParseDict

import rpc_v2_pb2 as pb
import rpc_v2_pb2_grpc as rpc


VIRTUAL = "virtual-station-01"
PHYSICAL = "physical-station-01"


def station_values(station, scenario):
    physical = station == PHYSICAL
    value = {
        "schema_version": "1.0", "station_id": station,
        "mode": "hardware" if physical else "simulation", "available": True,
        "virtual_digital": not physical, "virtual_analog": False,
        "physical_digital": physical, "physical_analog_routing": physical,
        "physical_execution_slots": int(physical), "topology_scan_supported": physical,
        "safety_gate_supported": physical, "guarded_run_supported": physical,
        "component_resolution_modes": ["HYBRID"] if physical else [],
        "instrument_capabilities": {
            "logic_analyzer": {"channels": 4, "runtime_reconfiguration_supported": False},
            "oscilloscope": {"channels": int(physical), "runtime_reconfiguration_supported": False},
            "generator": {"channels": int(physical), "runtime_reconfiguration_supported": physical,
                          **({"status": "READY", "supported_waveforms": ["SINE"], "offset_min_v": -1.0} if physical else {})},
        },
        "routing_resources": [
            {"resource_id": "private-route", "roles": ["INPUT_SOURCE"], "node_ids": ["private-node"]},
        ] if physical else [],
        "hardware_rpc_version": "2.0", "fpga_protocol_version": "fixture-fpga",
        "firmware_version": "" if scenario == "invalid" else "fixture-firmware",
        "hardware_profile_version": "fixture-profile",
        "breadboards": [{"id": "board1", "model": "board-fixture"}] if physical else [],
    }
    return ParseDict(value, pb.StationCapabilities())


@contextmanager
def fixture_hardware():
    class Hardware(rpc.HardwareServiceServicer):
        def __init__(self, scenario):
            self.scenario = scenario

        def GetCapabilities(self, request, context):
            if request.station_id not in (VIRTUAL, PHYSICAL) or request.experiment_id:
                context.abort(grpc.StatusCode.INVALID_ARGUMENT, "unrecognized fixture target")
            if self.scenario == "offline":
                context.abort(grpc.StatusCode.UNAVAILABLE, "isolated fixture offline")
            return station_values(request.station_id, self.scenario)

    servers = {}
    addresses = {}
    for name in ("ready", "offline", "invalid"):
        server = grpc.server(ThreadPoolExecutor(max_workers=2))
        rpc.add_HardwareServiceServicer_to_server(Hardware(name), server)
        port = server.add_insecure_port("127.0.0.1:0")
        assert port > 0
        server.start()
        addresses[name] = f"127.0.0.1:{port}"
        servers[name] = server
    try:
        yield addresses
    finally:
        for server in servers.values():
            server.stop(grace=2).wait(timeout=3)


if __name__ == "__main__":
    if sys.argv[1:] != ["serve"]:
        raise SystemExit("Usage: stations_fixture.py serve")
    with fixture_hardware() as addresses:
        print(json.dumps(addresses), flush=True)
        sys.stdin.buffer.read()
