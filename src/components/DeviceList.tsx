import { Cable, Mic, Radio, Smartphone, Trash2, Volume2 } from "lucide-react";

interface Device {
  id: string;
  name: string;
  deviceType: string;
  sampleRate: number;
  channels: number;
}

interface DeviceListProps {
  devices: Device[];
  title: string;
  selectedDevice: string | null;
  onSelectDevice: (deviceId: string) => void;
  onRemoveDevice?: (deviceId: string) => void;
}

const getDeviceIcon = (deviceType: string) => {
  if (deviceType.includes("Microphone")) return Mic;
  if (deviceType.includes("SpeakerLoopback")) return Radio;
  if (deviceType.includes("SpeakerOutput")) return Volume2;
  if (deviceType.includes("SystemAudio")) return Volume2;
  if (deviceType.includes("Virtual")) return Cable;
  if (deviceType.includes("AudioFile")) return Volume2;
  if (deviceType.includes("NetworkStream")) return Smartphone;
  return Mic;
};

const getDeviceLabel = (deviceType: string) => {
  if (deviceType.includes("Microphone")) return "Microphone input";
  if (deviceType.includes("SpeakerLoopback")) return "Speaker loopback input";
  if (deviceType.includes("SpeakerOutput")) return "Speaker output";
  if (deviceType.includes("Virtual")) return "Virtual cable";
  if (deviceType.includes("AudioFile")) return "Audio file";
  if (deviceType.includes("NetworkStream")) return "Network stream";
  return deviceType;
};

export function DeviceList({
  devices,
  title,
  selectedDevice,
  onSelectDevice,
  onRemoveDevice,
}: DeviceListProps) {
  return (
    <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
      <h3 className="text-lg font-semibold mb-4">{title}</h3>
      {devices.length === 0 ? (
        <p className="text-gray-400 text-sm">No devices detected</p>
      ) : (
        <div className="space-y-2">
          {devices.map((device) => {
            const Icon = getDeviceIcon(device.deviceType);
            const isSelected = selectedDevice === device.id;

            return (
              <div
                key={device.id}
                className={`w-full p-4 rounded-lg border-2 transition-all ${
                  isSelected
                    ? "border-primary-500 bg-primary-500/10"
                    : "border-gray-600 bg-gray-700/30"
                }`}
              >
                <div className="flex items-center gap-3">
                  <button
                    onClick={() => onSelectDevice(device.id)}
                    className="flex min-w-0 flex-1 items-center gap-3 text-left hover:text-primary-300"
                  >
                    <Icon className="w-5 h-5 shrink-0 text-primary-400" />
                    <div className="min-w-0 flex-1">
                      <div className="truncate font-medium">{device.name}</div>
                      <div className="text-xs text-gray-400 mt-1">
                        {getDeviceLabel(device.deviceType)} / {device.sampleRate} Hz / {device.channels} channels
                      </div>
                    </div>
                    {isSelected && <div className="w-3 h-3 shrink-0 rounded-full bg-green-500" />}
                  </button>
                  {onRemoveDevice && device.deviceType.includes("AudioFile") && (
                    <button
                      onClick={() => onRemoveDevice(device.id)}
                      title="Remove audio file"
                      className="shrink-0 rounded p-2 text-gray-400 hover:bg-gray-700 hover:text-red-400"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
