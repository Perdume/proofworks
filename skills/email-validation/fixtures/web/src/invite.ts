const EMAIL = /^\S+@\S+\.\S+$/g;

export function canInvite(email: string): boolean {
  return EMAIL.test(email) && email.toLowerCase().includes("@corp.example");
}
