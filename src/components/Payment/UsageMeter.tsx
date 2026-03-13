import { useAuthStore } from "../../stores/authStore";

export function UsageMeter() {
  const { renameBalance } = useAuthStore();

  const isLow = renameBalance <= 20;
  const isDepleted = renameBalance <= 0;

  return (
    <div
      className={`flex items-center gap-2 px-3 py-1.5 rounded-full text-xs font-medium ${
        isDepleted
          ? "bg-red-100 text-red-700"
          : isLow
            ? "bg-amber-100 text-amber-700"
            : "bg-green-100 text-green-700"
      }`}
    >
      <span>
        {isDepleted
          ? "No renames left"
          : `${renameBalance} renames remaining`}
      </span>
    </div>
  );
}
