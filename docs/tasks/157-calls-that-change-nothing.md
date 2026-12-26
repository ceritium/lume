# 157. Methods with ! that change nothing

Status: done

`post.comments.create!(text: "First")` did not compile: a method with `!` changes its variable, and what `post.comments` gives is in none, so the change would be lost. But this one changes nothing, it is only called as in Rails.

- [x] A method with `!` can be called on any value if neither it nor the methods that it calls on `self` change `self`. The compiler looks at the code, so there is nothing to declare.
- [x] The rest needs a variable as before, and says so: `push! changes a value: store it in a variable first`.

The cost: a method that starts to change `self` no longer compiles where it is called without a variable. That is the place where the change would be lost.
