-- Usage records table
CREATE TABLE public.usage_records (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES public.profiles(id) ON DELETE CASCADE,
    rename_count INTEGER NOT NULL,
    session_id TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_usage_user_id ON public.usage_records(user_id);
CREATE INDEX idx_usage_created_at ON public.usage_records(created_at);

ALTER TABLE public.usage_records ENABLE ROW LEVEL SECURITY;

CREATE POLICY "Users can insert own usage"
    ON public.usage_records FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Users can read own usage"
    ON public.usage_records FOR SELECT USING (auth.uid() = user_id);
