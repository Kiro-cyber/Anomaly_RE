import argparse
import os
import sys
import time
import subprocess
import hashlib
import ctypes
from ctypes import wintypes

# Set up 64-bit psapi / kernel32 signatures
if sys.platform != "win32":
    raise SystemExit("verify_phase3.py requires Windows (Win32 process/module APIs).")

kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
psapi = ctypes.WinDLL("psapi", use_last_error=True)

kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel32.OpenProcess.restype = wintypes.HANDLE

kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
kernel32.CloseHandle.restype = wintypes.BOOL

psapi.EnumProcessModules.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.HMODULE), wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
psapi.EnumProcessModules.restype = wintypes.BOOL

psapi.GetModuleFileNameExW.argtypes = [wintypes.HANDLE, wintypes.HMODULE, wintypes.LPWSTR, wintypes.DWORD]
psapi.GetModuleFileNameExW.restype = wintypes.DWORD

PROCESS_QUERY_INFORMATION = 0x0400
PROCESS_VM_READ = 0x0010

def get_hash(path):
    if not os.path.exists(path):
        return "MISSING"
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest().upper()

def get_loaded_modules(pid):
    h_proc = kernel32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
    if not h_proc:
        return []
    try:
        capacity = 1024
        while True:
            h_mods = (wintypes.HMODULE * capacity)()
            cb_needed = wintypes.DWORD()
            if not psapi.EnumProcessModules(
                h_proc, h_mods, ctypes.sizeof(h_mods), ctypes.byref(cb_needed)
            ):
                return []
            count = cb_needed.value // ctypes.sizeof(wintypes.HMODULE)
            if count <= capacity:
                modules = []
                for i in range(count):
                    mod_path = ctypes.create_unicode_buffer(32768)
                    if psapi.GetModuleFileNameExW(h_proc, h_mods[i], mod_path, len(mod_path)):
                        modules.append(os.path.basename(mod_path.value))
                return modules
            capacity = count
    finally:
        kernel32.CloseHandle(h_proc)

def run_case(name, exe_dir, exe_name, args, duration=4):
    print(f"\\n==========================================")
    print(f"RUNNING: {name}")
    exe_path = os.path.join(exe_dir, exe_name)
    result = {
        "name": name,
        "exit_code": "NOT_STARTED",
        "stable": False,
        "modules": [],
        "rust_dx12_loaded": False,
        "d3d12_loaded": False,
        "dxgi_loaded": False,
        "logs": [],
    }
    if not os.path.isfile(exe_path):
        result["exit_code"] = "EXECUTABLE_MISSING"
        result["error"] = f"{exe_path} not found"
        print(f"ERROR: {result['error']}")
        return result

    start_t = time.time()
    process = None
    try:
        process = subprocess.Popen([exe_path] + args, cwd=exe_dir)
        result["pid"] = process.pid
        modules_loaded = set()
        deadline = start_t + max(0.0, duration)
        while time.time() < deadline:
            if process.poll() is not None:
                result["exit_code"] = f"TERMINATED (Code {process.returncode})"
                break
            modules_loaded.update(get_loaded_modules(process.pid))
            time.sleep(min(0.5, max(0.0, deadline - time.time())))
        else:
            result["stable"] = process.poll() is None

        if result["stable"]:
            result["exit_code"] = "RUNNING_STABLE"
        result["modules"] = sorted(modules_loaded)
        lowered = {module.lower() for module in modules_loaded}
        result["rust_dx12_loaded"] = any("xray_render_dx12" in m for m in lowered)
        result["d3d12_loaded"] = "d3d12.dll" in lowered
        result["dxgi_loaded"] = "dxgi.dll" in lowered
    except Exception as exc:
        result["exit_code"] = f"ERROR: {exc}"
    finally:
        if process is not None and process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        if process is not None and process.returncode is not None and not result["stable"]:
            result["exit_code"] = f"TERMINATED (Code {process.returncode})"

    for root, _, files in os.walk(exe_dir):
        for filename in files:
            if filename.endswith(".log") and not filename.startswith("task-"):
                log_path = os.path.join(root, filename)
                try:
                    if os.path.getmtime(log_path) >= start_t - 2:
                        result["logs"].append(log_path)
                except OSError:
                    continue

    print(f"Exit Code: {result['exit_code']}")
    print(f"Stable during observation: {result['stable']}")
    print(f"Modules detected: {len(result['modules'])}")
    for log_path in result["logs"]:
        print(f"\\n--- LOG CONTENT ({os.path.basename(log_path)}) ---")
        try:
            with open(log_path, "r", errors="ignore") as log_file:
                print("".join(log_file.readlines()[-30:]))
        except OSError as exc:
            print(f"Could not read log {log_path}: {exc}")
    return result

def main():
    parser = argparse.ArgumentParser(description="Run the Phase 3 DX12 acceptance matrix.")
    parser.add_argument("--root", default=os.environ.get("XRAY_ANOMALY_ROOT", r"C:\falcon\Projects\Windows\xray-anomaly"), help="Anomaly installation root")
    root_dir = os.path.abspath(parser.parse_args().root)
    bin_dbg = os.path.join(root_dir, r"_build\_game\bin_dbg")
    exe_name = "AnomalyDX11.exe"
    dll_name = "xray_render_dx12.dll"
    dll_path = os.path.join(bin_dbg, dll_name)
    dll_bak = dll_path + ".missing_test_bak"
    
    print("==========================================")
    print("PHASE 3 VERIFICATION MATRIX RUNNER")
    print("MSVC Toolset: v145 (Release / LTCG / WPO)")
    print("Target Architecture: x86_64")
    print("==========================================")
    
    exe_hash = get_hash(os.path.join(bin_dbg, exe_name))
    dll_hash = get_hash(dll_path)
    print(f"Binary: {exe_name} (SHA256: {exe_hash})")
    print(f"Binary: {dll_name} (SHA256: {dll_hash})")
    
    # CASE 1: Pure Rust DX12 Present
    args_case1 = ["-use_rust_dx12", "-r5", "-nointro", "-nosound", "-pure_alloc", "-nosplashwindow"]
    res1 = run_case("Case 1 (Pure Rust DX12 Present)", bin_dbg, exe_name, args_case1, duration=4)
    
    # CASE 2: Default Legacy Fallback
    args_case2 = ["-nointro", "-nosound", "-pure_alloc", "-nosplashwindow"]
    res2 = run_case("Case 2 (Default Legacy Fallback)", bin_dbg, exe_name, args_case2, duration=4)
    
    # CASE 3: Controlled Missing DLL Test (Temporarily rename xray_render_dx12.dll)
    args_case3 = ["-use_rust_dx12", "-r5", "-nointro", "-nosound", "-pure_alloc", "-nosplashwindow", "-silent_error_mode"]
    res3 = {
        "exit_code": "ORIGINAL_DLL_MISSING",
        "stable": False,
        "rust_dx12_loaded": False,
        "d3d12_loaded": False,
        "dxgi_loaded": False,
    }
    if os.path.isfile(dll_path) and not os.path.exists(dll_bak):
        try:
            os.replace(dll_path, dll_bak)
            res3 = run_case("Case 3 (Controlled Missing DLL Test)", bin_dbg, exe_name, args_case3, duration=3)
        finally:
            if os.path.exists(dll_bak):
                os.replace(dll_bak, dll_path)
    else:
        reason = "backup path already exists" if os.path.exists(dll_bak) else "original DLL not found"
        res3["exit_code"] = f"CONTROLLED_TEST_UNAVAILABLE: {reason}"
        print(f"ERROR: cannot run controlled missing-DLL test: {reason} ({dll_path})")
            
    print("\n==========================================")
    print("PHASE 3 ACCEPTANCE MATRIX RESULTS")
    print("==========================================")
    print(f"| Case | Launch Args | Exit / Status | Rust DX12 Loaded | D3D12 / DXGI | Result |")
    print(f"|---|---|---|---|---|---|")
    case1_ok = res1.get("stable") and res1.get("rust_dx12_loaded") and res1.get("d3d12_loaded") and res1.get("dxgi_loaded")
    print(f"| Case 1: Pure Rust DX12 | `{' '.join(args_case1)}` | {res1.get('exit_code')} | {res1.get('rust_dx12_loaded')} | {res1.get('d3d12_loaded')} / {res1.get('dxgi_loaded')} | {'PASS' if case1_ok else 'FAIL'} |")
    case2_ok = res2.get("stable") and not res2.get("rust_dx12_loaded")
    print(f"| Case 2: Legacy Fallback | `{' '.join(args_case2)}` | {res2.get('exit_code')} | {res2.get('rust_dx12_loaded')} | {res2.get('d3d12_loaded')} / {res2.get('dxgi_loaded')} | {'PASS' if case2_ok else 'FAIL'} |")
    case3_ok = res3.get("stable") and not res3.get("rust_dx12_loaded")
    print(f"| Case 3: Missing DLL Test | `{' '.join(args_case3)}` | {res3.get('exit_code')} | {res3.get('rust_dx12_loaded')} | {res3.get('d3d12_loaded')} / {res3.get('dxgi_loaded')} | {'PASS' if case3_ok else 'FAIL'} |")
    print("==========================================")
    raise SystemExit(0 if case1_ok and case2_ok and case3_ok else 1)

if __name__ == "__main__":
    main()
