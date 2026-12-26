# 161. Why an account is not valid

Status: done

The accounts that `mvc` generates asked `sign_up` for a user, and nil was always "has an account". It was true because `uniqueness` is the only rule of `User`. With one more, such as `validates email, email: true`, a wrong address would have an account.

- [x] The controller saves the user, and shows what the model says is wrong, in the language of the site.
- [x] The same in `examples/blog`, which told somebody who signed up that the password was wrong.
