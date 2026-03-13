import { useAuthStore } from "../../stores/authStore";

export function UsagePanel() {
  const { renameBalance } = useAuthStore();

  const freeTotal = 100;
  const used = freeTotal - Math.max(0, renameBalance);
  const percentage = Math.min(100, (used / freeTotal) * 100);

  return (
    <section className="bg-white rounded-lg border border-gray-200 p-5">
      <h3 className="text-sm font-semibold text-gray-700 mb-4">
        Usage & Credits
      </h3>

      <div className="space-y-4">
        {/* Usage bar */}
        <div>
          <div className="flex justify-between text-sm mb-1">
            <span className="text-gray-600">Renames used</span>
            <span className="font-medium text-gray-900">
              {used} / {renameBalance > 0 ? freeTotal : freeTotal}
            </span>
          </div>
          <div className="w-full h-2 bg-gray-200 rounded-full overflow-hidden">
            <div
              className={`h-full rounded-full transition-all duration-500 ${
                percentage > 80 ? "bg-red-500" : percentage > 50 ? "bg-amber-500" : "bg-green-500"
              }`}
              style={{ width: `${percentage}%` }}
            />
          </div>
          <p className="text-xs text-gray-500 mt-1">
            {renameBalance > 0
              ? `${renameBalance} renames remaining`
              : "Free tier exhausted"}
          </p>
        </div>

        {/* Purchase credits */}
        {renameBalance <= 20 && (
          <div className="bg-blue-50 border border-blue-200 rounded-lg p-4">
            <p className="text-sm font-medium text-blue-800 mb-1">
              Need more renames?
            </p>
            <p className="text-xs text-blue-600 mb-3">
              Get 1,000 additional renames for just $2.50
            </p>
            <button
              className="px-4 py-2 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 transition-colors"
              onClick={() => {
                // Paddle checkout will be integrated here in Phase 6
                console.log("Opening Paddle checkout...");
              }}
            >
              Purchase Credits
            </button>
          </div>
        )}

        {/* Refund policy */}
        <p className="text-xs text-gray-400">
          Not satisfied? We offer up to 2 refunds per account.
        </p>
      </div>
    </section>
  );
}
