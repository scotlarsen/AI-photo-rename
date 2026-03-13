-- Payments table
CREATE TABLE public.payments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES public.profiles(id) ON DELETE CASCADE,
    paddle_transaction_id TEXT UNIQUE NOT NULL,
    amount_cents INTEGER NOT NULL,
    currency TEXT NOT NULL DEFAULT 'USD',
    renames_purchased INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'completed',
    refunded_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_payments_user_id ON public.payments(user_id);

ALTER TABLE public.payments ENABLE ROW LEVEL SECURITY;

CREATE POLICY "Users can read own payments"
    ON public.payments FOR SELECT USING (auth.uid() = user_id);

-- Computed view for available renames
CREATE OR REPLACE VIEW public.user_rename_balance AS
SELECT
    p.id AS user_id,
    p.free_renames_remaining
    + COALESCE(
        (SELECT SUM(pay.renames_purchased)
         FROM public.payments pay
         WHERE pay.user_id = p.id AND pay.status = 'completed'), 0
    )
    - p.total_renames_used AS available_renames
FROM public.profiles p;
