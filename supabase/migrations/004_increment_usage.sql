-- RPC function to atomically increment usage counters
-- Called by the client after a successful rename batch
CREATE OR REPLACE FUNCTION public.increment_usage(p_user_id UUID, p_count INTEGER)
RETURNS VOID AS $$
BEGIN
    UPDATE public.profiles
    SET total_renames_used = total_renames_used + p_count,
        free_renames_remaining = GREATEST(0, free_renames_remaining - p_count),
        updated_at = now()
    WHERE id = p_user_id;
END;
$$ LANGUAGE plpgsql SECURITY DEFINER;
