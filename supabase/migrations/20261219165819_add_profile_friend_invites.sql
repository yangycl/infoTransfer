ALTER TABLE public.profiles
    ADD COLUMN invited_by uuid REFERENCES public.profiles(id) ON DELETE SET NULL,
    ADD COLUMN invited_users uuid[] NOT NULL DEFAULT ARRAY[]::uuid[];

CREATE INDEX profiles_invited_by_idx ON public.profiles (invited_by);

REVOKE SELECT ON TABLE public.profiles FROM PUBLIC, anon, authenticated;
GRANT SELECT (id, username, created_at, avatar_url)
    ON TABLE public.profiles TO anon, authenticated;

REVOKE INSERT, DELETE ON TABLE public.profiles FROM PUBLIC, anon, authenticated;
REVOKE UPDATE ON TABLE public.profiles FROM PUBLIC, anon, authenticated;
GRANT UPDATE (username, avatar_url) ON TABLE public.profiles TO authenticated;

CREATE FUNCTION public.send_friend_invite(p_invitee_id uuid)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
DECLARE
    v_inviter_id uuid := auth.uid();
    v_updated_id uuid;
BEGIN
    IF v_inviter_id IS NULL THEN
        RAISE EXCEPTION 'Authentication is required';
    END IF;

    IF p_invitee_id IS NULL OR p_invitee_id = v_inviter_id THEN
        RAISE EXCEPTION 'A user cannot invite themselves';
    END IF;

    PERFORM 1
    FROM public.profiles
    WHERE id = v_inviter_id
    FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Inviter profile was not found';
    END IF;

    UPDATE public.profiles
    SET invited_by = v_inviter_id
    WHERE id = p_invitee_id
      AND invited_by IS NULL
    RETURNING id INTO v_updated_id;

    IF v_updated_id IS NULL THEN
        RAISE EXCEPTION 'Invitee profile was not found or has already been invited';
    END IF;

    UPDATE public.profiles
    SET invited_users = array_append(invited_users, p_invitee_id)
    WHERE id = v_inviter_id;
END;
$function$;

REVOKE ALL ON FUNCTION public.send_friend_invite(uuid) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION public.send_friend_invite(uuid) TO authenticated;

CREATE FUNCTION public.get_my_invite_relations()
RETURNS TABLE (id uuid, invited_by uuid, invited_users uuid[])
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
    SELECT profile.id, profile.invited_by, profile.invited_users
    FROM public.profiles AS profile
    WHERE profile.id = (SELECT auth.uid());
$function$;

CREATE FUNCTION public.list_my_invitees()
RETURNS TABLE (id uuid, username text)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
    SELECT profile.id, profile.username
    FROM public.profiles AS profile
    WHERE profile.invited_by = (SELECT auth.uid())
    ORDER BY profile.username ASC;
$function$;

REVOKE ALL ON FUNCTION public.get_my_invite_relations() FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION public.list_my_invitees() FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION public.get_my_invite_relations() TO authenticated;
GRANT EXECUTE ON FUNCTION public.list_my_invitees() TO authenticated;

CREATE FUNCTION public.remove_deleted_profile_invitee()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
BEGIN
    IF OLD.invited_by IS NOT NULL THEN
        UPDATE public.profiles
        SET invited_users = array_remove(invited_users, OLD.id)
        WHERE id = OLD.invited_by;
    END IF;
    RETURN OLD;
END;
$function$;

REVOKE ALL ON FUNCTION public.remove_deleted_profile_invitee() FROM PUBLIC, anon, authenticated;

CREATE TRIGGER remove_deleted_profile_invitee
AFTER DELETE ON public.profiles
FOR EACH ROW
EXECUTE FUNCTION public.remove_deleted_profile_invitee();