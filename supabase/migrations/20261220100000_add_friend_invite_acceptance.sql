ALTER TABLE public.profiles
    ADD COLUMN invite_accepted_at timestamptz,
    ADD COLUMN accepted_room_id uuid REFERENCES public.rooms(id) ON DELETE SET NULL;

CREATE FUNCTION public.list_my_pending_friend_invites()
RETURNS TABLE (inviter_id uuid, username text)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
    SELECT inviter.id, inviter.username
    FROM public.profiles AS invitee
    JOIN public.profiles AS inviter ON inviter.id = invitee.invited_by
    WHERE invitee.id = (SELECT auth.uid())
      AND invitee.invite_accepted_at IS NULL;
$function$;

CREATE FUNCTION public.accept_my_friend_invite()
RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
DECLARE
    v_user_id uuid := auth.uid();
    v_inviter_id uuid;
    v_user_accepted_at timestamptz;
    v_existing_room_id uuid;
    v_inviter_name text;
    v_user_name text;
    v_room_id uuid;
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'Authentication is required';
    END IF;

    SELECT invited_by, invite_accepted_at, accepted_room_id
    INTO v_inviter_id, v_user_accepted_at, v_existing_room_id
    FROM public.profiles
    WHERE id = v_user_id
    FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'User profile was not found';
    END IF;

    IF v_user_accepted_at IS NOT NULL THEN
        IF v_existing_room_id IS NULL THEN
            RAISE EXCEPTION 'The accepted chat room no longer exists';
        END IF;
        RETURN v_existing_room_id;
    END IF;

    IF v_inviter_id IS NULL THEN
        RAISE EXCEPTION 'There is no pending friend invitation';
    END IF;

    SELECT username INTO v_user_name
    FROM public.profiles
    WHERE id = v_user_id;

    SELECT username INTO v_inviter_name
    FROM public.profiles
    WHERE id = v_inviter_id
    FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Inviter profile was not found';
    END IF;

    INSERT INTO public.rooms (name, created_by)
    VALUES (v_user_name || ' & ' || v_inviter_name, v_user_id)
    RETURNING id INTO v_room_id;

    INSERT INTO public.room_members (room_id, user_id)
    VALUES (v_room_id, v_inviter_id);

    UPDATE public.profiles
    SET invite_accepted_at = now(),
        accepted_room_id = v_room_id
    WHERE id = v_user_id;

    RETURN v_room_id;
END;
$function$;

REVOKE ALL ON FUNCTION public.list_my_pending_friend_invites() FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION public.accept_my_friend_invite() FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION public.list_my_pending_friend_invites() TO authenticated;
GRANT EXECUTE ON FUNCTION public.accept_my_friend_invite() TO authenticated;