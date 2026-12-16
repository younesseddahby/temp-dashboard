// Phase 0 sensor spike — Windows backend.
//
// Reads sensors through LibreHardwareMonitorLib and prints ONE JSON
// snapshot in the common model shared with the Linux backend.
// Read-only. CPU/motherboard sensors usually need administrator rights;
// without them those fields stay null and land in "missing" — never faked.
//
// Usage:
//   thermal-spike-windows.exe            one snapshot, then exit
//   thermal-spike-windows.exe --watch 1  snapshot every 1s (JSON lines)

using System.Text.Json;
using LibreHardwareMonitor.Hardware;

class UpdateVisitor : IVisitor
{
    public void VisitComputer(IComputer computer) => computer.Traverse(this);
    public void VisitHardware(IHardware hardware)
    {
        hardware.Update();
        foreach (var sub in hardware.SubHardware) sub.Accept(this);
    }
    public void VisitSensor(ISensor sensor) { }
    public void VisitParameter(IParameter parameter) { }
}

class Program
{
    static int Main(string[] args)
    {
        int? watchSecs = null;
        for (int i = 0; i + 1 < args.Length; i++)
            if (args[i] == "--watch" && int.TryParse(args[i + 1], out var s))
                watchSecs = Math.Max(1, s);

        var computer = new Computer
        {
            IsCpuEnabled = true,
            IsGpuEnabled = true,
            IsMemoryEnabled = true,
            IsMotherboardEnabled = true,
            IsStorageEnabled = true,
        };
        computer.Open();
        try
        {
            while (true)
            {
                computer.Accept(new UpdateVisitor());
                Console.WriteLine(JsonSerializer.Serialize(Snapshot(computer)));
                if (watchSecs is null) break;
                Thread.Sleep(watchSecs.Value * 1000);
            }
        }
        finally
        {
            computer.Close();
        }
        return 0;
    }

    static object Snapshot(Computer computer)
    {
        double? cpuTemp = null, cpuLoad = null, gpuTemp = null;
        string? gpuName = null;
        var fans = new List<object>();
        var storage = new List<object>();
        double? ramUsedGb = null, ramTotalGb = null;
        var missing = new List<string>();

        foreach (var hw in AllHardware(computer))
        {
            foreach (var sensor in hw.Sensors)
            {
                if (sensor.Value is not float value) continue;
                string name = sensor.Name;
                switch (hw.HardwareType)
                {
                    case HardwareType.Cpu:
                        if (sensor.SensorType == SensorType.Temperature &&
                            (name.Contains("Package") || name.Contains("Tctl") ||
                             name.Contains("Tdie") || name.Contains("Core Max")))
                            cpuTemp = Math.Round(value, 1);
                        else if (sensor.SensorType == SensorType.Temperature && cpuTemp is null)
                            cpuTemp = Math.Round(value, 1);
                        if (sensor.SensorType == SensorType.Load && name.Contains("Total"))
                            cpuLoad = Math.Round(value, 1);
                        break;
                    case HardwareType.GpuNvidia:
                    case HardwareType.GpuAmd:
                    case HardwareType.GpuIntel:
                        if (sensor.SensorType == SensorType.Temperature &&
                            (name.Contains("Core") || gpuTemp is null))
                        {
                            gpuTemp = Math.Round(value, 1);
                            gpuName = hw.Name;
                        }
                        break;
                    case HardwareType.Storage:
                        if (sensor.SensorType == SensorType.Temperature)
                            storage.Add(new { label = hw.Name, temp_c = Math.Round(value, 1) });
                        break;
                    case HardwareType.Memory:
                        // LibreHardwareMonitor reports memory as Data sensors in GB
                        if (sensor.SensorType == SensorType.Data && name.Contains("Used"))
                            ramUsedGb = Math.Round(value, 1);
                        if (sensor.SensorType == SensorType.Data && name.Contains("Available"))
                            ramTotalGb = Math.Round((ramUsedGb ?? 0) + value, 1);
                        break;
                }
                if (sensor.SensorType == SensorType.Fan)
                    fans.Add(new { label = $"{hw.Name} {name}", rpm = (long)value });
            }
        }

        if (cpuTemp is null) missing.Add("cpu_temp");
        if (gpuTemp is null) missing.Add("gpu_temp");
        if (fans.Count == 0) missing.Add("fan_rpm");
        if (storage.Count == 0) missing.Add("storage_temp");
        missing.Add("battery_health"); // spike: battery via WMI comes in Phase 1

        return new
        {
            timestamp = DateTimeOffset.UtcNow.ToUnixTimeSeconds(),
            device = new { model = (string?)null, os = "windows", is_laptop = false },
            cpu = new { temp_c = cpuTemp, load_pct = cpuLoad },
            gpu = new { name = gpuName, temp_c = gpuTemp },
            fans,
            storage,
            ram = new { used_gb = ramUsedGb, total_gb = ramTotalGb },
            battery = new
            {
                charge_pct = (double?)null,
                health_pct = (double?)null,
                cycles = (long?)null,
                watts = (double?)null,
            },
            missing,
        };
    }

    static IEnumerable<IHardware> AllHardware(Computer computer)
    {
        foreach (var hw in computer.Hardware)
        {
            yield return hw;
            foreach (var sub in hw.SubHardware) yield return sub;
        }
    }
}
