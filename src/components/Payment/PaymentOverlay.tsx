import { useState } from "react";
import { useAuthStore } from "../../stores/authStore";
import { openCheckout } from "../../lib/checkout";

interface PaymentOverlayProps {
  onClose: () => void;
  photosToRename: number;
}

export function PaymentOverlay({ onClose, photosToRename }: PaymentOverlayProps) {
  const { user, renameBalance } = useAuthStore();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const shortfall = photosToRename - renameBalance;
  const creditsNeeded = Math.ceil(shortfall / 1000) * 1000;
  const cost = (creditsNeeded / 1000) * 2.5;

  const handlePurchase = async () => {
    if (!user?.email) {
      setError("Please sign in first");
      return;
    }

    setLoading(true);
    setError(null);

    try {
      await openCheckout(user.id, user.email, () => {
        // Checkout completed — close overlay so balance refreshes
        onClose();
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "Payment failed");
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
      <div className="bg-white rounded-xl shadow-2xl max-w-md w-full mx-4">
        <div className="p-6">
          <h2 className="text-xl font-bold text-gray-900 mb-2">
            Rename Credits Needed
          </h2>

          <div className="bg-amber-50 border border-amber-200 rounded-lg p-4 mb-4">
            <p className="text-sm text-amber-800">
              You want to rename <strong>{photosToRename}</strong> photos but
              only have <strong>{Math.max(0, renameBalance)}</strong> renames
              remaining.
            </p>
          </div>

          <div className="bg-gray-50 rounded-lg p-4 mb-4">
            <div className="flex justify-between text-sm mb-2">
              <span className="text-gray-600">Credits needed</span>
              <span className="font-medium">{creditsNeeded} renames</span>
            </div>
            <div className="flex justify-between text-sm">
              <span className="text-gray-600">Price</span>
              <span className="font-bold text-lg text-gray-900">
                ${cost.toFixed(2)}
              </span>
            </div>
            <p className="text-xs text-gray-400 mt-2">
              $2.50 per 1,000 renames
            </p>
          </div>

          {error && (
            <div className="p-3 bg-red-50 border border-red-200 rounded-md text-sm text-red-700 mb-4">
              {error}
            </div>
          )}

          <div className="flex gap-3">
            <button
              onClick={onClose}
              className="flex-1 px-4 py-2.5 text-sm font-medium text-gray-700 border border-gray-300 rounded-md hover:bg-gray-50"
            >
              Cancel
            </button>
            <button
              onClick={handlePurchase}
              disabled={loading}
              className="flex-1 px-4 py-2.5 text-sm font-medium text-white bg-green-600 rounded-md hover:bg-green-700 disabled:opacity-50"
            >
              {loading ? "Opening checkout..." : `Purchase for $${cost.toFixed(2)}`}
            </button>
          </div>

          <p className="text-xs text-gray-400 text-center mt-3">
            Secure payment via Stripe. Opens in your browser. Up to 2 refunds if not satisfied.
          </p>
        </div>
      </div>
    </div>
  );
}
