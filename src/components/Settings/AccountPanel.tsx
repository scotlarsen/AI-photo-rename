import { useAuthStore } from "../../stores/authStore";
import { signOut } from "../../lib/supabase";

export function AccountPanel() {
  const { user, isAuthenticated, logout } = useAuthStore();

  const handleSignOut = async () => {
    try {
      await signOut();
      logout();
    } catch {
      // Still clear local state even if remote signout fails
      logout();
    }
  };

  return (
    <section className="bg-white rounded-lg border border-gray-200 p-5">
      <h3 className="text-sm font-semibold text-gray-700 mb-4">Account</h3>

      {isAuthenticated && user ? (
        <div className="space-y-3">
          <div className="flex items-center justify-between">
            <div>
              <p className="text-sm font-medium text-gray-900">{user.email}</p>
              <p className="text-xs text-gray-500">
                Member since{" "}
                {new Date(user.created_at).toLocaleDateString()}
              </p>
            </div>
            <button
              onClick={handleSignOut}
              className="px-3 py-1.5 text-sm text-red-600 border border-red-200 rounded-md hover:bg-red-50"
            >
              Sign Out
            </button>
          </div>
        </div>
      ) : (
        <div className="text-center py-4">
          <p className="text-sm text-gray-500 mb-3">
            Sign in to track your usage and purchase rename credits
          </p>
          <p className="text-xs text-gray-400">
            You can use the app without an account for up to 100 free renames
          </p>
        </div>
      )}
    </section>
  );
}
