import { useState, useEffect } from "react";
import { useAuthStore } from "../../stores/authStore";
import { openCheckout } from "../../lib/checkout";
import { getPaymentHistory, getRenameBalance, requestRefund } from "../../lib/supabase";

interface Payment {
  id: string;
  transaction_id: string;
  amount_cents: number;
  currency: string;
  renames_purchased: number;
  status: string;
  created_at: string;
  refunded_at: string | null;
}

export function UsagePanel() {
  const { user, isAuthenticated, renameBalance, setRenameBalance } = useAuthStore();
  const [payments, setPayments] = useState<Payment[]>([]);
  const [purchaseLoading, setPurchaseLoading] = useState(false);
  const [purchaseError, setPurchaseError] = useState<string | null>(null);
  const [showHistory, setShowHistory] = useState(false);
  const [refundingId, setRefundingId] = useState<string | null>(null);
  const [refundError, setRefundError] = useState<string | null>(null);

  // renameBalance is the remaining credit count from the DB (free tier + purchased - used).
  // We don't know the lifetime total, so we show remaining as a simple count.
  const freeTotal = 100;
  // For users who haven't purchased, cap shows 100. For purchasers, cap is their balance rounded up.
  const totalCredits = renameBalance <= freeTotal ? freeTotal : Math.ceil(renameBalance / 100) * 100;
  const used = Math.max(0, totalCredits - renameBalance);
  const percentage = totalCredits > 0 ? Math.min(100, (used / totalCredits) * 100) : 0;

  // Load payment history when expanded
  useEffect(() => {
    if (showHistory && isAuthenticated && user) {
      getPaymentHistory(user.id)
        .then((data) => setPayments(data || []))
        .catch((err) => console.warn("Failed to load payment history:", err));
    }
  }, [showHistory, isAuthenticated, user]);

  const handlePurchase = async () => {
    if (!isAuthenticated || !user?.email) {
      setPurchaseError("Please sign in to purchase credits.");
      return;
    }
    setPurchaseLoading(true);
    setPurchaseError(null);
    try {
      await openCheckout(user.id, user.email);
      // Checkout opens in browser — poll for updated balance after
      // Use a brief delay then refresh balance
      setTimeout(async () => {
        try {
          const newBalance = await getRenameBalance(user.id);
          setRenameBalance(newBalance);
        } catch {}
        setPurchaseLoading(false);
      }, 3000);
    } catch (err) {
      setPurchaseError(err instanceof Error ? err.message : "Payment failed");
      setPurchaseLoading(false);
    }
  };

  const handleRefund = async (paymentId: string) => {
    if (!confirm("Are you sure you want to request a refund for this payment?")) return;
    setRefundingId(paymentId);
    setRefundError(null);
    try {
      const result = await requestRefund(paymentId);
      if (result.success) {
        // Refresh payment history and balance
        if (user) {
          const [updatedPayments, newBalance] = await Promise.all([
            getPaymentHistory(user.id),
            getRenameBalance(user.id),
          ]);
          setPayments(updatedPayments || []);
          setRenameBalance(newBalance);
        }
      } else {
        setRefundError(result.error || "Refund failed");
      }
    } catch (err) {
      setRefundError(err instanceof Error ? err.message : "Refund failed");
    } finally {
      setRefundingId(null);
    }
  };

  return (
    <section className="bg-white dark:bg-gray-800 rounded-lg border border-gray-200 dark:border-gray-700 p-5">
      <h3 className="text-sm font-semibold text-gray-700 dark:text-gray-300 mb-4">
        Usage & Credits
      </h3>

      <div className="space-y-4">
        {/* Usage bar */}
        <div>
          <div className="flex justify-between text-sm mb-1">
            <span className="text-gray-600 dark:text-gray-400">Renames remaining</span>
            <span className="font-medium text-gray-900 dark:text-gray-100">
              {renameBalance}
            </span>
          </div>
          <div className="w-full h-2 bg-gray-200 dark:bg-gray-600 rounded-full overflow-hidden">
            <div
              className={`h-full rounded-full transition-all duration-500 ${
                percentage > 80 ? "bg-red-500" : percentage > 50 ? "bg-amber-500" : "bg-green-500"
              }`}
              style={{ width: `${percentage}%` }}
            />
          </div>
          <p className="text-xs text-gray-500 dark:text-gray-400 mt-1">
            {renameBalance > 0
              ? `${renameBalance} renames remaining`
              : "Free tier exhausted"}
          </p>
        </div>

        {/* Purchase credits */}
        {renameBalance <= 20 && (
          <div className="bg-blue-50 dark:bg-blue-900/30 border border-blue-200 dark:border-blue-800 rounded-lg p-4">
            <p className="text-sm font-medium text-blue-800 dark:text-blue-200 mb-1">
              Need more renames?
            </p>
            <p className="text-xs text-blue-600 dark:text-blue-400 mb-3">
              Get 1,000 additional renames for just $2.50
            </p>
            {purchaseError && (
              <p className="text-xs text-red-600 dark:text-red-400 mb-2">{purchaseError}</p>
            )}
            <button
              className="px-4 py-2 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 disabled:opacity-50 transition-colors"
              onClick={handlePurchase}
              disabled={purchaseLoading}
            >
              {purchaseLoading ? "Processing..." : "Purchase Credits"}
            </button>
          </div>
        )}

        {/* Payment history */}
        {isAuthenticated && (
          <div>
            <button
              onClick={() => setShowHistory(!showHistory)}
              className="text-xs text-blue-600 dark:text-blue-400 hover:underline"
            >
              {showHistory ? "Hide" : "Show"} payment history
            </button>
            {showHistory && (
              <div className="mt-2 space-y-2">
                {payments.length === 0 ? (
                  <p className="text-xs text-gray-400">No payments yet.</p>
                ) : (
                  payments.map((p) => (
                    <div
                      key={p.id}
                      className="flex items-center justify-between text-xs p-2 bg-gray-50 dark:bg-gray-700 rounded"
                    >
                      <div>
                        <span className="text-gray-700 dark:text-gray-300">
                          {new Date(p.created_at).toLocaleDateString()}
                        </span>
                        <span className="ml-2 text-gray-500 dark:text-gray-400">
                          {p.renames_purchased} renames
                        </span>
                      </div>
                      <div className="flex items-center gap-2">
                        <span className="font-medium text-gray-900 dark:text-gray-100">
                          ${(p.amount_cents / 100).toFixed(2)}
                        </span>
                        {p.status === "completed" && (
                          <button
                            onClick={() => handleRefund(p.id)}
                            disabled={refundingId === p.id}
                            className="px-1.5 py-0.5 text-[10px] text-red-600 dark:text-red-400 border border-red-300 dark:border-red-700 rounded hover:bg-red-50 dark:hover:bg-red-900/30 disabled:opacity-50"
                          >
                            {refundingId === p.id ? "..." : "Refund"}
                          </button>
                        )}
                        {p.status === "refunded" && (
                          <span className="px-1.5 py-0.5 bg-amber-100 dark:bg-amber-900/50 text-amber-700 dark:text-amber-300 rounded text-[10px]">
                            Refunded
                          </span>
                        )}
                      </div>
                    </div>
                  ))
                )}
              {refundError && (
                  <p className="text-xs text-red-600 dark:text-red-400 mt-1">{refundError}</p>
                )}
              </div>
            )}
          </div>
        )}

        {/* Refund policy */}
        <p className="text-xs text-gray-400 dark:text-gray-500">
          Not satisfied? We offer up to 2 refunds per account.
        </p>
      </div>
    </section>
  );
}
