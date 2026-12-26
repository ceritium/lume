# 143. Several resources under the same address

Status: done

- [x] `resources admin_posts: AdminPostsController, path: "/admin/posts"`, and the same in `paths`. Before, a
  zone of a site needed a controller to share out its requests and functions for its addresses by hand.
- [x] One line in `draw`, with `c.under?("/admin")`, asks for an account in all of them. The routes and that
  line see the same decoded path, so `/%61dmin/posts` does not get past it.
- [x] `uniqueness: true, scope: Seat.where(room: room)`: no other of those has it.

There is no `namespace`: it would hide which address each resource has.
