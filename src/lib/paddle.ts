// Paddle.js integration for payment checkout
// Docs: https://developer.paddle.com/paddlejs/overview

declare global {
  interface Window {
    Paddle?: {
      Initialize: (options: { token: string; environment?: string }) => void;
      Checkout: {
        open: (options: {
          items: Array<{ priceId: string; quantity: number }>;
          customData?: Record<string, string>;
          customer?: { email: string };
          successUrl?: string;
        }) => void;
      };
    };
  }
}

const PADDLE_CLIENT_TOKEN = import.meta.env.VITE_PADDLE_CLIENT_TOKEN || "";
const PADDLE_PRICE_ID = import.meta.env.VITE_PADDLE_PRICE_ID || "";
const PADDLE_ENV = import.meta.env.VITE_PADDLE_ENV || "sandbox";

let paddleInitialized = false;

export function initPaddle(): Promise<void> {
  if (paddleInitialized) return Promise.resolve();

  return new Promise((resolve, reject) => {
    // Load Paddle.js script
    const script = document.createElement("script");
    script.src = "https://cdn.paddle.com/paddle/v2/paddle.js";
    script.onload = () => {
      if (window.Paddle) {
        window.Paddle.Initialize({
          token: PADDLE_CLIENT_TOKEN,
          environment: PADDLE_ENV as "sandbox" | "production",
        });
        paddleInitialized = true;
        resolve();
      } else {
        reject(new Error("Paddle.js failed to load"));
      }
    };
    script.onerror = () => reject(new Error("Failed to load Paddle.js script"));
    document.head.appendChild(script);
  });
}

export async function openCheckout(userId: string, userEmail: string) {
  await initPaddle();

  if (!window.Paddle) {
    throw new Error("Paddle not initialized");
  }

  window.Paddle.Checkout.open({
    items: [{ priceId: PADDLE_PRICE_ID, quantity: 1 }],
    customData: { user_id: userId },
    customer: { email: userEmail },
  });
}
