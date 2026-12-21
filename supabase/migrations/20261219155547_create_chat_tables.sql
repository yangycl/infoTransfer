CREATE SCHEMA chat_private;

REVOKE ALL ON SCHEMA chat_private FROM PUBLIC, anon, authenticated;
GRANT USAGE ON SCHEMA chat_private TO authenticated;

CREATE TABLE public.rooms (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name text,
    created_at timestamptz NOT NULL DEFAULT now(),
    created_by uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE
);

CREATE TABLE public.room_members (
    room_id uuid NOT NULL REFERENCES public.rooms(id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    joined_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (room_id, user_id)
);

CREATE TABLE public.messages (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    room_id uuid NOT NULL REFERENCES public.rooms(id) ON DELETE CASCADE,
    sender_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    content text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX rooms_created_by_idx ON public.rooms (created_by);
CREATE INDEX room_members_user_id_idx ON public.room_members (user_id);
CREATE INDEX messages_room_id_created_at_idx ON public.messages (room_id, created_at);
CREATE INDEX messages_sender_id_idx ON public.messages (sender_id);

CREATE FUNCTION chat_private.is_room_member(p_room_id uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
    SELECT EXISTS (
        SELECT 1
        FROM public.room_members AS member
        WHERE member.room_id = p_room_id
          AND member.user_id = (SELECT auth.uid())
    );
$function$;

CREATE FUNCTION chat_private.is_room_creator(p_room_id uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
    SELECT EXISTS (
        SELECT 1
        FROM public.rooms AS room
        WHERE room.id = p_room_id
          AND room.created_by = (SELECT auth.uid())
    );
$function$;

CREATE FUNCTION chat_private.add_room_creator_as_member()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET row_security = off
AS $function$
BEGIN
    INSERT INTO public.room_members (room_id, user_id)
    VALUES (NEW.id, NEW.created_by);
    RETURN NEW;
END;
$function$;

REVOKE ALL ON FUNCTION chat_private.is_room_member(uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION chat_private.is_room_creator(uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION chat_private.add_room_creator_as_member() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION chat_private.is_room_member(uuid) TO authenticated;
GRANT EXECUTE ON FUNCTION chat_private.is_room_creator(uuid) TO authenticated;

CREATE TRIGGER add_room_creator_as_member
AFTER INSERT ON public.rooms
FOR EACH ROW
EXECUTE FUNCTION chat_private.add_room_creator_as_member();

ALTER TABLE public.rooms ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.room_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.messages ENABLE ROW LEVEL SECURITY;

CREATE POLICY rooms_select_members
ON public.rooms
FOR SELECT
TO authenticated
USING (chat_private.is_room_member(id));

CREATE POLICY rooms_insert_self_as_creator
ON public.rooms
FOR INSERT
TO authenticated
WITH CHECK (created_by = (SELECT auth.uid()));

CREATE POLICY rooms_update_members
ON public.rooms
FOR UPDATE
TO authenticated
USING (chat_private.is_room_member(id))
WITH CHECK (chat_private.is_room_member(id));

CREATE POLICY rooms_delete_creator
ON public.rooms
FOR DELETE
TO authenticated
USING (created_by = (SELECT auth.uid()));

CREATE POLICY room_members_select_members
ON public.room_members
FOR SELECT
TO authenticated
USING (chat_private.is_room_member(room_id));

CREATE POLICY room_members_insert_creator
ON public.room_members
FOR INSERT
TO authenticated
WITH CHECK (chat_private.is_room_creator(room_id));

CREATE POLICY messages_select_members
ON public.messages
FOR SELECT
TO authenticated
USING (chat_private.is_room_member(room_id));

CREATE POLICY messages_insert_members_as_sender
ON public.messages
FOR INSERT
TO authenticated
WITH CHECK (
    sender_id = (SELECT auth.uid())
    AND chat_private.is_room_member(room_id)
);

REVOKE ALL PRIVILEGES ON TABLE public.rooms, public.room_members, public.messages
FROM PUBLIC, anon, authenticated;

GRANT SELECT ON TABLE public.rooms TO authenticated;
GRANT INSERT (name, created_by) ON TABLE public.rooms TO authenticated;
GRANT UPDATE (name) ON TABLE public.rooms TO authenticated;
GRANT DELETE ON TABLE public.rooms TO authenticated;

GRANT SELECT ON TABLE public.room_members TO authenticated;
GRANT INSERT (room_id, user_id) ON TABLE public.room_members TO authenticated;

GRANT SELECT ON TABLE public.messages TO authenticated;
GRANT INSERT (room_id, sender_id, content) ON TABLE public.messages TO authenticated;